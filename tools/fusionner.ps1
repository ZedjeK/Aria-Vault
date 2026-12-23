<#
.SYNOPSIS
Fusionne une pull request une fois ses checks verts, puis remet le poste au propre.

.DESCRIPTION
Le script lit la PR et les règles de la branche qu'elle vise, montre ce qu'il va faire et demande ton accord. Il attend
ensuite les checks, relit la PR, et la fusionne en squash (à défaut, par la seule méthode que le dépôt permet), sur la
tête que tu as acceptée et aucune autre. Il met alors à jour la branche par défaut, et supprime la branche locale de la
PR si elle a exactement la tête fusionnée.

    .\tools\fusionner.ps1 -Pr 12                      le plan, la question, l'attente, la fusion
    .\tools\fusionner.ps1 -Pr 12 -Montrer             essai à blanc : le plan seul, rien n'est fusionné
    .\tools\fusionner.ps1 -Pr 12 -Oui                 sans la question (console non interactive)
    .\tools\fusionner.ps1 -Pr 12 -AttenteMinutes 60   attend jusqu'à une heure, au lieu de 30 minutes

Il refuse, en disant pourquoi : une PR fermée, en brouillon ou en conflit ; un check en échec ; une branche visée qui
n'exige aucun check, car rien ne prouverait que la PR est bonne ; une tête qui a changé pendant l'attente ; des
changements en attente dans ce dossier ; un dépôt local qui n'est pas celui de la PR. Il ne contourne aucune règle du
dépôt : ce que GitHub bloque reste bloqué.

Dans un arbre de travail secondaire, la branche par défaut est souvent ouverte ailleurs : il ne force rien, et dit les
commandes qui restent à lancer. Un refus est une erreur (code de retour 1). Une fois la PR fusionnée, un rangement
incomplet n'est qu'un avertissement.

Retour arrière : une PR fusionnée se défait par une nouvelle PR (« git revert »). Une branche locale supprimée se recrée
par « git branch <nom> <tête> » ; la tête est affichée.
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    # Le numéro de la PR, dans le dépôt de ce dossier.
    [Parameter(Mandatory)][ValidateRange(1, 2147483647)]
    [int]$Pr,

    # Combien de minutes attendre les checks, au plus. 0 : ne pas attendre.
    [ValidateRange(0, 240)]
    [int]$AttenteMinutes = 30,

    # Essai à blanc : le plan seul, rien n'est fusionné ni changé sur le poste.
    [switch]$Montrer,

    # Tient l'accord pour donné : sous un PowerShell non interactif, la question ne peut pas se poser.
    [switch]$Oui
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$racine = Split-Path -Parent $PSScriptRoot

# ----- Ce qui décide : ces fonctions reçoivent des données lues, et ne lisent ni n'écrivent rien -----

# Un champ d'un objet lu en JSON, ou $null s'il n'y est pas : en mode strict, le lire directement arrêterait le script.
function Lire-Champ($objet, [string[]]$chemin) {
    foreach ($nom in $chemin) {
        if ($null -eq $objet -or $null -eq $objet.PSObject.Properties[$nom]) { return $null }
        $objet = $objet.$nom
    }
    return $objet
}

function Rendre-Verdict([string]$etat, [string]$raison) { return [pscustomobject]@{ Etat = $etat; Raison = $raison } }

# Les checks d'une PR, d'après son statusCheckRollup : « réussi », « ignoré », « en cours » ou « en échec ». Un check
# relancé compte par son dernier passage. S'il en reste un qui n'a pas fini, il est en cours : GitHub ne donne pas de
# vraie date à un passage qui attend son tour, et un ancien passage vert semblerait le plus récent.
function Lister-Check([object[]]$passages) {
    $groupes = @($passages | Where-Object { $_ } | Group-Object { "$(Lire-Champ $_ 'workflowName')/$(Lire-Champ $_ 'name')$(Lire-Champ $_ 'context')" })
    foreach ($groupe in $groupes) {
        $etats = @($groupe.Group | Sort-Object { Lire-Champ $_ 'startedAt' } | ForEach-Object {
                # Un statut de commit a un « state », un check un « status » et une « conclusion ».
                $fin = "$(Lire-Champ $_ 'conclusion')$(Lire-Champ $_ 'state')"
                if ((Lire-Champ $_ 'status') -notin $null, 'COMPLETED' -or $fin -in '', 'PENDING', 'EXPECTED') { 'en cours' }
                elseif ($fin -eq 'SUCCESS') { 'réussi' }
                elseif ($fin -in 'NEUTRAL', 'SKIPPED') { 'ignoré' }
                else { 'en échec' }
            })
        [pscustomobject]@{
            Nom  = "$(Lire-Champ $groupe.Group[0] 'name')$(Lire-Champ $groupe.Group[0] 'context')"
            Etat = if ($etats -contains 'en cours') { 'en cours' } else { $etats[-1] }
        }
    }
}

# Les checks qu'une branche exige, d'après ses règles (rulesets) et sa protection classique.
function Lister-Exige([object[]]$regles, [string[]]$classiques) {
    $noms = @($classiques) + @($regles | Where-Object { $_ } | ForEach-Object { Lire-Champ $_ 'parameters', 'required_status_checks' } |
            ForEach-Object { Lire-Champ $_ 'context' })
    return @($noms | Where-Object { $_ } | Sort-Object -Unique)
}

# Juge une PR : « prête », « attente », « bloquée » (ses checks sont verts, mais GitHub la retient) ou « refus ».
function Juger-Pr($lue, [string[]]$exiges) {
    $base = $lue.baseRefName
    if ($lue.state -eq 'MERGED') { return Rendre-Verdict 'refus' 'elle est déjà fusionnée' }
    if ($lue.state -ne 'OPEN') { return Rendre-Verdict 'refus' 'elle est fermée' }
    if ($lue.isDraft) { return Rendre-Verdict 'refus' 'c''est encore un brouillon (« gh pr ready » le rend prêt)' }
    if (@($exiges | Where-Object { $_ }).Count -eq 0) {
        return Rendre-Verdict 'refus' "aucun check n'est exigé sur « $base », rien ne prouverait qu'elle est bonne : pose la protection du dépôt (.\tools\proteger-depot.ps1)"
    }
    if ($lue.mergeable -eq 'CONFLICTING' -or $lue.mergeStateStatus -eq 'DIRTY') { return Rendre-Verdict 'refus' "elle est en conflit avec « $base »" }
    if ($lue.mergeStateStatus -eq 'BEHIND') { return Rendre-Verdict 'refus' "elle est en retard sur « $base », et le dépôt l'exige à jour : « gh pr update-branch »" }

    $checks = @(Lister-Check $lue.statusCheckRollup)
    $rates = @($checks | Where-Object { $_.Etat -eq 'en échec' } | ForEach-Object { $_.Nom })
    if ($rates.Count -gt 0) { return Rendre-Verdict 'refus' "check en échec : $($rates -join ', ')" }
    $manquants = @($checks | Where-Object { $_.Etat -eq 'en cours' } | ForEach-Object { "$($_.Nom) (en cours)" })
    foreach ($nom in $exiges) {
        $etats = @($checks | Where-Object { $_.Nom -eq $nom } | ForEach-Object { $_.Etat })
        if ($etats.Count -eq 0) { $manquants += "$nom (pas encore lancé)" }
        elseif ($etats -notcontains 'réussi' -and $etats -notcontains 'en cours') { return Rendre-Verdict 'refus' "check exigé mais ignoré, il ne prouve rien : $nom" }
    }
    if ($manquants.Count -gt 0) { return Rendre-Verdict 'attente' "en attente : $($manquants -join ', ')" }

    if ($lue.mergeable -eq 'UNKNOWN' -or $lue.mergeStateStatus -eq 'UNKNOWN') { return Rendre-Verdict 'attente' 'GitHub calcule encore si elle peut se fusionner' }
    if ($lue.mergeStateStatus -in 'CLEAN', 'HAS_HOOKS') { return Rendre-Verdict 'prête' '' }
    return Rendre-Verdict 'bloquée' "ses checks sont verts, mais une règle du dépôt la retient ($($lue.mergeStateStatus)) : relecture demandée, conversation ouverte, alerte de sécurité"
}

# La méthode de fusion : squash si le dépôt le permet, sinon la seule permise, sinon $null. Les règles d'une branche
# peuvent en retirer aux réglages du dépôt.
function Choisir-Methode($reglages, [object[]]$regles) {
    $permises = @(
        if (Lire-Champ $reglages 'allow_squash_merge') { 'squash' }
        if (Lire-Champ $reglages 'allow_merge_commit') { 'merge' }
        if (Lire-Champ $reglages 'allow_rebase_merge') { 'rebase' }
    )
    foreach ($regle in $regles) {
        $laissees = @(Lire-Champ $regle 'parameters', 'allowed_merge_methods' | Where-Object { $_ })
        if ($laissees.Count -gt 0) { $permises = @($permises | Where-Object { $_ -in $laissees }) }
    }
    if ($permises -contains 'squash') { return 'squash' }
    if ($permises.Count -eq 1) { return $permises[0] }
    return $null
}

# Ce qui remet le poste au propre après la fusion : les gestes de git à lancer ici, et ce qui reste à faire à la main.
# $poste : la branche ouverte ici, celles des autres arbres de travail (nom, dossier), la tête de la branche de la PR.
function Choisir-Rangement($poste, [string]$defaut, [string]$branche, [string]$tete) {
    $gestes = New-Object Collections.Generic.List[object]
    $reste = New-Object Collections.Generic.List[string]
    $ici = $poste.Ici
    if ($ici -eq $branche -and -not $poste.Ailleurs[$defaut]) {
        $gestes.Add(@('switch', $defaut))
        $ici = $defaut
    }
    if ($ici -eq $defaut) { $gestes.Add(@('pull', '--ff-only')) }
    elseif ($poste.Ailleurs[$defaut]) { $reste.Add("« $defaut » est ouverte dans un autre arbre : git -C `"$($poste.Ailleurs[$defaut])`" pull --ff-only") }
    else { $reste.Add("tu es sur $(if ($ici) { "« $ici »" } else { 'une tête détachée' }), et tu y restes : git switch $defaut, puis git pull --ff-only") }

    # Une PR peut venir de la branche par défaut d'un fork : la nôtre porte alors le même nom, sans être la sienne.
    if (-not $poste.Tete -or $branche -eq $defaut) { }
    elseif ($poste.Tete -ne $tete) { $reste.Add("la branche locale « $branche » est gardée : sa tête ($($poste.Tete.Substring(0, 7))) n'est pas celle qui a été fusionnée") }
    elseif ($ici -eq $branche) { $reste.Add("« $branche » est ouverte ici : une fois cet arbre de travail retiré, git branch -D -- $branche") }
    elseif ($poste.Ailleurs[$branche]) { $reste.Add("« $branche » est ouverte dans un autre arbre ($($poste.Ailleurs[$branche])) : une fois qu'il est retiré, git branch -D -- $branche") }
    else { $gestes.Add(@('branch', '-D', '--', $branche)) }
    return [pscustomobject]@{ Gestes = $gestes.ToArray(); Reste = $reste.ToArray() }
}

# ----- Ce qui lit et ce qui écrit -----

# Les pauses, en secondes, avant de refaire une lecture de GitHub. Un geste qui écrit n'est jamais refait.
$pauses = 2, 5, 15

# Lance git ou gh, et rend ses lignes ; une erreur sinon, avec ce qu'il a dit. Son code de retour est lu avant toute
# autre commande, et sa sortie est en UTF-8.
function Lancer([string]$programme, [string[]]$arguments, [switch]$Lecture) {
    for ($essai = 0; ; $essai++) {
        $encodage = [Console]::OutputEncoding
        $ErrorActionPreference = 'Continue'
        try {
            [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
            $tout = @(& $programme @arguments 2>&1)
            $code = $LASTEXITCODE
        }
        finally { [Console]::OutputEncoding = $encodage }
        $ErrorActionPreference = 'Stop'
        if ($code -eq 0) { return , @($tout | Where-Object { $_ -isnot [Management.Automation.ErrorRecord] } | ForEach-Object { "$_" }) }
        $erreurs = @($tout | Where-Object { $_ -is [Management.Automation.ErrorRecord] } | ForEach-Object { "$_" }) -join ' '
        # Un refus de GitHub ne change pas d'un essai à l'autre, sauf « trop long » (408) et « trop de demandes » (429).
        $refus = $erreurs -match 'HTTP 4(?!08|29)\d\d|Could not resolve to a'
        if (-not $Lecture -or $refus -or $essai -ge $pauses.Count) { throw "$programme $($arguments[0..1] -join ' ') a échoué (code $code) : $erreurs" }
        Write-Host "  GitHub ne répond pas, nouvel essai dans $($pauses[$essai]) s…"
        Start-Sleep -Seconds $pauses[$essai]
    }
}

function Lire-Pr {
    $champs = 'title,url,state,isDraft,mergeable,mergeStateStatus,baseRefName,headRefName,headRefOid,statusCheckRollup'
    return "$(Lancer gh @('pr', 'view', "$Pr", '--repo', $depot, '--json', $champs) -Lecture)" | ConvertFrom-Json
}

function Lire-Poste([string]$branche) {
    $ici = "$(Lancer git @('branch', '--show-current'))"
    $ailleurs = @{}
    $dossier = ''
    foreach ($ligne in (Lancer git @('worktree', 'list', '--porcelain'))) {
        if ($ligne -match '\Aworktree (.+)\z') { $dossier = $Matches[1].Replace('/', '\') }
        elseif ($ligne -match '\Abranch refs/heads/(.+)\z' -and $Matches[1] -ne $ici) { $ailleurs[$Matches[1]] = $dossier }
    }
    return [pscustomobject]@{ Ici = $ici; Ailleurs = $ailleurs; Tete = "$(Lancer git @('branch', '--list', '--format=%(objectname)', '--', $branche))" }
}

foreach ($programme in 'git', 'gh') { if (-not (Get-Command $programme -ErrorAction SilentlyContinue)) { throw "$programme est introuvable." } }
Push-Location -LiteralPath $racine
try {
    if ((Lancer git @('status', '--porcelain')).Count -gt 0) {
        throw 'Arrêt : des changements sont en attente dans ce dossier. Committe-les ou mets-les de côté (« git stash -u »), puis relance.'
    }
    $depot = (Lancer gh @('repo', 'view', '--json', 'nameWithOwner', '--jq', '.nameWithOwner') -Lecture)[0]
    # L'adresse d'origin ne s'affiche jamais entière : elle peut porter un jeton.
    $origine = if ("$(Lancer git @('remote', 'get-url', 'origin'))" -match '[:/]([^:/@]+/[^:/@]+?)(\.git)?/?\z') { $Matches[1] } else { 'illisible' }
    if ($origine -ne $depot) { throw "Arrêt : ce dossier suit « $origine », et la PR est dans « $depot ». Lance le script du dépôt de la PR." }

    $lue = Lire-Pr
    $branche = $lue.headRefName
    $base = $lue.baseRefName
    $tete = $lue.headRefOid
    # Pas de guillemets doubles dans un filtre --jq : Windows PowerShell 5.1 les perd en route.
    $reglages = "$(Lancer gh @('api', "repos/$depot", '--jq', '{default_branch, allow_squash_merge, allow_merge_commit, allow_rebase_merge} | @json') -Lecture)" | ConvertFrom-Json
    $visee = [uri]::EscapeDataString($base)
    $regles = @(foreach ($ligne in (Lancer gh @('api', "repos/$depot/rules/branches/$visee", '--paginate', '--jq', '.[] | @json') -Lecture)) { $ligne | ConvertFrom-Json })
    $classiques = Lancer gh @('api', "repos/$depot/branches/$visee", '--jq', '.protection.required_status_checks.contexts[]?') -Lecture
    $exiges = @(Lister-Exige $regles $classiques)
    $avis = Juger-Pr $lue $exiges

    Write-Host "PR #$Pr de $depot : $($lue.title)"
    Write-Host "  $($lue.url)"
    if ($avis.Etat -eq 'refus') { throw "Arrêt : la PR #$Pr ne se fusionne pas, $($avis.Raison)." }
    $methode = Choisir-Methode $reglages $regles
    if (-not $methode) { throw "Arrêt : $depot ne permet ni le squash, ni une méthode de fusion et une seule. Fusionne la PR sur GitHub." }
    $rangement = Choisir-Rangement (Lire-Poste $branche) $reglages.default_branch $branche $tete
    Write-Host "  « $branche » vers « $base », tête $($tete.Substring(0, 7))"
    Write-Host "  checks exigés : $($exiges -join ', ')"
    Write-Host "  état : $(if ($avis.Etat -eq 'prête') { 'prête' } else { $avis.Raison })"
    Write-Host "  fusion : $methode, sur cette tête et aucune autre"
    foreach ($geste in $rangement.Gestes) { Write-Host "  puis ici : git $($geste -join ' ')" }
    foreach ($ligne in $rangement.Reste) { Write-Host "  il te restera : $ligne" }
    if ($Montrer) {
        Write-Host 'Essai à blanc : rien n''a été fusionné ni changé.'
        return
    }
    if (-not $Oui) {
        try { $reponse = "$(Read-Host "Fusionner la PR #$Pr$(if ($avis.Etat -ne 'prête') { ' dès qu''elle est prête' }) ? (o/N)")".Trim() }
        catch { throw 'La question ne peut pas se poser ici : relance avec -Oui.' }
        if ($reponse -notin 'o', 'oui') {
            Write-Host 'Annulé : rien n''a été fusionné.'
            return
        }
    }

    # La PR est relue juste avant la fusion, et tant qu'elle n'est pas prête. Une ligne seulement quand la raison change.
    $limite = [DateTime]::UtcNow.AddMinutes($AttenteMinutes)
    $dite = $avis.Raison
    $retenue = 0
    if ($avis.Etat -ne 'prête') { Write-Host "J'attends, $AttenteMinutes min au plus." }
    while ($true) {
        $lue = Lire-Pr
        if ($lue.headRefOid -ne $tete -or $lue.baseRefName -ne $base) {
            throw "Arrêt : la tête a changé, ou la branche visée ($($tete.Substring(0, 7)) devient $("$($lue.headRefOid)".Substring(0, 7)), vers « $($lue.baseRefName) »). Relis la PR #$Pr, puis relance."
        }
        $avis = Juger-Pr $lue $exiges
        if ($avis.Etat -eq 'prête') { break }
        # Un check qui finit ne libère pas la PR à la seconde : elle n'est tenue pour retenue qu'à la troisième lecture.
        $retenue = if ($avis.Etat -eq 'bloquée') { $retenue + 1 } else { 0 }
        if ($avis.Etat -eq 'refus' -or $retenue -ge 3) { throw "Arrêt : la PR #$Pr ne se fusionne pas, $($avis.Raison)." }
        if ([DateTime]::UtcNow -ge $limite) { throw "Arrêt, $AttenteMinutes min passées : $($avis.Raison). Rien n'est fusionné ; relance plus tard, ou avec un -AttenteMinutes plus long." }
        if ($avis.Raison -ne $dite) {
            Write-Host "  $($avis.Raison)"
            $dite = $avis.Raison
        }
        Start-Sleep -Seconds 15
    }

    # Une seule demande. Si sa réponse se perd, c'est l'état de la PR qui dit si elle est passée.
    $erreur = ''
    try { $null = Lancer gh @('pr', 'merge', "$Pr", '--repo', $depot, "--$methode", '--match-head-commit', $tete) }
    catch { $erreur = " $($_.Exception.Message)" }
    $fusionnee = $false
    foreach ($pause in 0, 2, 5, 15) {
        Start-Sleep -Seconds $pause
        try { $fusionnee = (Lire-Pr).state -eq 'MERGED' }
        catch {
            $erreur += " $($_.Exception.Message)"
            break
        }
        if ($fusionnee) { break }
    }
    if (-not $fusionnee) { throw "Fusion demandée, mais la PR #$Pr n'est pas lue fusionnée.$erreur Regarde-la avant de relancer : $($lue.url)" }
    Write-Host "PR #$Pr fusionnée dans « $base » ($methode, tête $($tete.Substring(0, 7)))."

    # Relu : le poste a pu changer pendant l'attente. La PR est fusionnée, un geste qui échoue ici ne fait que se dire.
    $rangement = Choisir-Rangement (Lire-Poste $branche) $reglages.default_branch $branche $tete
    for ($i = 0; $i -lt $rangement.Gestes.Count; $i++) {
        try {
            $null = Lancer git $rangement.Gestes[$i]
            Write-Host "  git $($rangement.Gestes[$i] -join ' ')"
        }
        catch {
            $suite = @($rangement.Gestes | Select-Object -Skip $i | ForEach-Object { "git $($_ -join ' ')" }) -join ', puis '
            Write-Warning "La PR est fusionnée, mais le poste n'est pas remis au propre : $($_.Exception.Message) Il te reste : $suite"
            break
        }
    }
    foreach ($ligne in $rangement.Reste) { Write-Host "  il te reste : $ligne" }
}
finally { Pop-Location }
