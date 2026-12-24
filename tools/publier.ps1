<#
.SYNOPSIS
Les deux gestes d'une release qui restent à la personne qui la sort : poser le tag, puis publier le brouillon relu.

.DESCRIPTION
Fichier du socle commun : le même dans toutes les applis et dans le dépôt modèle.

Deux appels séparés, chacun confirmé avant d'écrire quoi que ce soit : il faut taper le numéro de version, et la touche
Entrée seule annule.

    .\tools\publier.ps1 -Version 1.4.0              contrôles, tag annoté, suivi du run, brouillon affiché
    .\tools\publier.ps1 -Version 1.4.0 -Suivre      reprend le suivi d'un tag déjà poussé, sans rien écrire
    .\tools\publier.ps1 -Version 1.4.0 -Publier     contrôle du brouillon et de ses fichiers, publication, relecture
    .\tools\publier.ps1 -Version 1.4.0 -WhatIf      les contrôles seuls, rien n'est écrit
    .\tools\publier.ps1 -Version 1.4.0 -Commit <sha>   le tag, seulement si la branche est encore à ce commit
    .\tools\publier.ps1 -Version 1.4.0 -Oui         sans la question de confirmation (console non interactive)

Avant le tag, tout est bloquant : dépôt GitHub lisible par gh, branche par défaut propre et identique à celle de
GitHub, version du dépôt égale à -Version, notes de version complètes, tag absent en local et sur GitHub, check
« tests » réussi sur le commit. Les cases « Avant le tag » de docs/RECETTE.md sont rappelées : le script ne peut pas
les vérifier, c'est à toi. Le tag est posé sur ce commit, écrit en entier ; il n'est jamais déplacé ni supprimé.
Ce que ce commit a de plus que le dernier essai (à blanc, ou version d'essai) est listé : le tag le ferait sortir sans
que personne l'ait essayé. Dans le dépôt modèle, c'est le résultat du workflow « Essai des applis » sur ce contenu qui
est dit. Avec -Commit, une branche qui a bougé depuis le commit donné arrête tout.

Une lecture de GitHub qui échoue sans refus de sa part (coupure, délai, erreur 5xx) est refaite trois fois, de plus en
plus espacée. Un geste qui écrit (tag, push, publication) n'est jamais refait seul. Suivi coupé après le push : relance
avec -Suivre.

Avant la publication : brouillon trouvé, chaque fichier joint accompagné de son .sha256, empreinte recalculée sur le
fichier téléchargé, attestation de provenance vérifiée (gh attestation verify). Dans une appli, les fichiers joints sont
son zip et ceux que déclare tools\release-en-plus.txt, ni plus ni moins. Dans le zip de l'appli : un seul dossier,
fichiers.txt qui dit exactement ce qu'il contient, et un exe dont Windows accepte le manifeste (rien n'est exécuté).
Une appli qui livre exprès un fichier hors de cette liste, ou dans un sous-dossier, le déclare dans
tools\zip-en-plus.txt (un chemin par ligne, écrit depuis le dossier du zip, « # » pour un commentaire) : le contrôle
l'accepte, sans l'extraire, et reste strict pour tout le reste.
Une appli dont une ancienne version ne sait lire qu'un zip à plat, sans dossier, le déclare dans tools\zip-a-plat.txt,
en y écrivant pourquoi : son zip doit alors avoir cette forme, et passe les mêmes contrôles.
Avec -Secrets, l'exe du zip est aussi lancé dans un profil jetable (tools\essai-profil.ps1) : un plantage arrête tout.
« -Publier -WhatIf » joue tous ces contrôles sans rien publier. Une version d'essai
(1.4.0-essai.2, décision 0014) part toujours en préversion ; -Prerelease y envoie aussi une version normale, pour
la tester sans prévenir les utilisateurs. Relancé ensuite sans -Prerelease, il la rend courante, après les mêmes
contrôles et la même question.

Avec -AttendreChecks (et -Publier), le script attend d'abord, au plus -AttenteMinutes, les checks du commit du tag que
le ruleset n'exige pas mais qui peuvent finir après lui : « squelettes » s'il y a ce workflow, et les analyses CodeQL
s'il y a codeql.yml. Il refuse de publier si l'un échoue, ou manque à la fin de l'attente.

Dans le dépôt modèle, la version est celle du socle (socle/coeur/Cargo.toml) et les notes sont la section du journal
(docs/MODELE-JOURNAL.md). Dans une appli : tools\version.ps1 et tools\verifier-release.ps1.

.EXAMPLE
.\tools\publier.ps1 -Version 1.4.0 -WhatIf

.EXAMPLE
.\tools\publier.ps1 -Version 1.4.0 -Publier -Secrets civitai, huggingface

.EXAMPLE
.\tools\publier.ps1 -Version 2.18.0 -Publier -AttendreChecks
#>
#Requires -Version 5.1
[CmdletBinding(SupportsShouldProcess)]
param(
    # La version à sortir, sans le « v » : X.Y.Z, ou X.Y.Z-essai.N pour une version d'essai.
    [Parameter(Mandatory)]
    [ValidatePattern('\A\d+\.\d+\.\d+(-essai\.[1-9]\d*)?\z')]
    [string]$Version,

    # Avant le tag : le commit essayé et contrôlé (« -WhatIf » le donne). Une PR fusionnée depuis arrête tout.
    [ValidatePattern('\A[0-9a-fA-F]{7,40}\z')]
    [string]$Commit,

    # Publie le brouillon de cette version, ou rend courante sa préversion déjà publiée, au lieu de poser le tag.
    [switch]$Publier,

    # Reprend le suivi des runs d'un tag déjà poussé, puis affiche le brouillon. N'écrit rien.
    [switch]$Suivre,

    # Publie en préversion : jamais « latest », aucune mise à jour proposée aux utilisateurs.
    [switch]$Prerelease,

    # Temps maximal d'attente des runs déclenchés par le tag, et des checks attendus par -AttendreChecks.
    [ValidateRange(5, 120)]
    [int]$AttenteMinutes = 30,

    # Avec -Publier : attend « squelettes » et les analyses CodeQL du commit du tag, et refuse de publier sans eux.
    [switch]$AttendreChecks,

    # Avec -Publier : lance l'exe du zip dans un profil jetable avant de publier. Les noms des secrets de l'appli, @()
    # si elle n'en a aucun (voir tools\essai-profil.ps1, qui les remplace par de fausses clés). Ne vaut pas pour une
    # appli élevée.
    [AllowEmptyCollection()]
    [string[]]$Secrets,

    # Tient la confirmation pour donnée : sous un PowerShell non interactif, la question ne peut pas se poser.
    [switch]$Oui
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
# Les fonctions héritent de cette préférence ; -WhatIf garde la main, et -Confirm demandé explicitement aussi.
if ($Oui -and -not $PSBoundParameters.ContainsKey('Confirm')) { $ConfirmPreference = 'None' }

if ($AttendreChecks -and -not $Publier) { throw '-AttendreChecks ne vaut qu''avec -Publier : avant le tag, le check « tests » est déjà exigé.' }
if ($Commit -and ($Publier -or $Suivre)) { throw '-Commit ne vaut qu''avant le tag : ensuite, c''est le tag qui dit le commit.' }
if ($Suivre -and $Publier) { throw '-Suivre et -Publier ne vont pas ensemble : suis d''abord le tag, relis le brouillon, puis publie.' }

$racine = Split-Path -Parent $PSScriptRoot
$tag = "v$Version"
$essai = $Version -match '-essai\.'
# Les pauses, en secondes, entre deux essais d'une même lecture.
$delaisLecture = 2, 5, 15

# Lance un programme natif (git, gh) ; renvoie ses lignes de sortie, ou lève une erreur avec ce qu'il a dit. Sous
# Windows PowerShell 5.1, une sortie d'erreur redirigée arrêterait le script : on lit son code de retour à la place.
#   -PeutEchouer : $null à tout échec, pour une lecture locale où l'échec est une réponse.
#   -Lecture     : refaite après une pause tant que GitHub n'a pas répondu par un refus. Jamais pour un geste qui écrit.
#   -SiAbsent    : avec -Lecture, $null si GitHub répond 404, et seulement là : une coupure n'est pas une absence.
function Lancer([string]$programme, [string[]]$arguments, [switch]$PeutEchouer, [switch]$Lecture, [switch]$SiAbsent) {
    $pauses = @(if ($Lecture) { $delaisLecture })
    for ($essaiNo = 0; ; $essaiNo++) {
        $ErrorActionPreference = 'Continue'
        $tout = @(& $programme @arguments 2>&1)
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($code -eq 0) {
            return , @($tout | Where-Object { $_ -isnot [Management.Automation.ErrorRecord] } | ForEach-Object { "$_" })
        }
        if ($PeutEchouer) { return $null }
        $erreurs = @($tout | Where-Object { $_ -is [Management.Automation.ErrorRecord] } | ForEach-Object { "$_" }) -join ' '
        if ($SiAbsent -and $erreurs -match 'HTTP 404') { return $null }
        # Un refus (4xx) ne changera pas au prochain essai, sauf un délai dépassé (408) ou trop de demandes (429).
        $refus = $erreurs -match 'HTTP 4(?!08|29)\d\d'
        if ($refus -or $essaiNo -ge $pauses.Count) {
            throw "$programme $($arguments -join ' ') a échoué (code $code) : $erreurs"
        }
        Write-Host "  GitHub ne répond pas ($programme $($arguments[0])), nouvel essai dans $($pauses[$essaiNo]) s…"
        Start-Sleep -Seconds $pauses[$essaiNo]
    }
}

# $quoi dit ce qui est attendu : le même texte sert à la réussite et, annoncé comme manqué, à l'arrêt.
function Verifier([bool]$condition, [string]$quoi) {
    if (-not $condition) { throw "Arrêt, contrôle manqué : $quoi" }
    Write-Host "  ok  $quoi"
}

# La version du dépôt : celle du socle dans le dépôt modèle, celle de tools\version.ps1 dans une appli.
function Lire-Version {
    $crate = Join-Path $racine 'socle\coeur\Cargo.toml'
    if (Test-Path -LiteralPath $crate) {
        $texte = [IO.File]::ReadAllText($crate, [Text.Encoding]::UTF8)
        $trouve = [regex]::Match($texte, '(?m)^version\s*=\s*"([^"]+)"')
        if (-not $trouve.Success) { throw "Version introuvable dans $crate." }
        return $trouve.Groups[1].Value
    }
    return "$(& (Join-Path $PSScriptRoot 'version.ps1') | Select-Object -Last 1)".Trim()
}

# Les notes de version : la section du journal dans le dépôt modèle, verifier-release.ps1 dans une appli.
function Verifier-NoteDeVersion {
    $journal = Join-Path $racine 'docs\MODELE-JOURNAL.md'
    if (Test-Path -LiteralPath (Join-Path $racine 'socle\coeur\Cargo.toml')) {
        $texte = [IO.File]::ReadAllText($journal, [Text.Encoding]::UTF8)
        $motif = "(?ms)^## $([regex]::Escape($tag))\s*\r?\n(.*?)(?=^## v|\z)"
        $section = [regex]::Match($texte, $motif)
        Verifier ($section.Success -and $section.Groups[1].Value.Trim()) "docs/MODELE-JOURNAL.md a sa section « ## $tag »"
        Verifier (-not $section.Groups[1].Value.Contains('[à compléter')) 'la section ne garde aucun « [à compléter] »'
        return
    }
    # Lancer lève une erreur sur tout code non nul : $LASTEXITCODE vaut 0 ici, et seul verifier-release.ps1 le change.
    & (Join-Path $PSScriptRoot 'verifier-release.ps1') -Tag $tag
    Verifier ($LASTEXITCODE -eq 0) 'notes, fiche projet et licences complètes (verifier-release.ps1)'
}

# La release de ce tag, brouillon compris (un brouillon ne se lit pas par releases/tags/<tag>).
function Lire-Release([string]$depot) {
    # Le tri se fait ici, pas dans --jq : Windows PowerShell 5.1 perd les guillemets doubles passés à un programme natif.
    $lignes = Lancer gh @('api', "repos/$depot/releases?per_page=30", '--jq', '.[] | @json') -Lecture
    $trouvees = @($lignes | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.tag_name -eq $tag })
    if ($trouvees.Count -eq 0) { return $null }
    return $trouvees[0]
}

# Les cases « Avant le tag » de la recette : rien ne les vérifie, elles se relisent au moment où elles comptent.
function Afficher-AvantLeTag {
    $recette = Join-Path $racine 'docs\RECETTE.md'
    $section = $null
    if (Test-Path -LiteralPath $recette -PathType Leaf) {
        $texte = [IO.File]::ReadAllText($recette, [Text.Encoding]::UTF8)
        $section = [regex]::Match($texte, '(?ms)^## Avant le tag[^\r\n]*\r?\n(.*?)(?=^## |\z)')
    }
    if ($null -eq $section -or -not $section.Success) {
        Write-Warning 'Section « Avant le tag » introuvable dans docs\RECETTE.md : relis la recette toi-même.'
        return
    }
    $cases = [regex]::Matches($section.Groups[1].Value, '(?m)^- \[[ xX]\] .*(\r?\n {2,}\S.*)*')
    Write-Host ''
    Write-Host 'Avant le tag (docs\RECETTE.md) : as-tu fait tout ceci ?'
    foreach ($case in $cases) { Write-Host "  $($case.Value.TrimEnd())" }
    Write-Host ''
}

# Une touche Entrée ne publie rien : la confirmation est le numéro de version, tapé en entier. -Oui et -Confirm:$false
# passent la question (la préférence vaut alors « None »).
function Confirmer-Version([string]$geste) {
    if ($ConfirmPreference -eq 'None') { return $true }
    try { $saisie = Read-Host "$geste. Tape $Version pour confirmer (Entrée seule annule)" }
    catch { throw 'La question ne peut pas se poser ici : relance avec -Oui.' }
    if ("$saisie".Trim() -ceq $Version) { return $true }
    Write-Host 'Annulé : rien n''a été écrit.'
    return $false
}

# Le commit du tag sur GitHub, ou $null si le tag n'y est pas.
function Lire-CommitDuTag([string]$depot) {
    $lu = Lancer gh @('api', "repos/$depot/git/ref/tags/$tag", '--jq', '.object | @json') -Lecture -SiAbsent
    if ($null -eq $lu) { return $null }
    $objet = $lu[0] | ConvertFrom-Json
    # Un tag annoté désigne un objet « tag », qui désigne le commit.
    if ($objet.type -eq 'tag') { return (Lancer gh @('api', "repos/$depot/git/tags/$($objet.sha)", '--jq', '.object.sha') -Lecture)[0] }
    return $objet.sha
}

# Le modèle ne livre pas d'exe : son essai, ce sont les applis qui passent leurs contrôles avec lui (workflow « Essai des
# applis »). Il vaut pour ce commit s'il a porté sur le même contenu : celui de la PR de version compte, une fois
# fusionnée. Ne refuse jamais : une appli peut échouer pour une raison à elle, c'est à toi d'en juger.
function Lire-EssaiDuSocle([string]$depot, [string]$branche, [string]$sha) {
    if (-not (Test-Path -LiteralPath (Join-Path $racine '.github\workflows\essai-applis.yml') -PathType Leaf)) { return }
    $contenu = (Lancer git @('rev-parse', "$sha^{tree}"))[0]
    $adresse = "repos/$depot/actions/workflows/essai-applis.yml/runs?per_page=10"
    $champs = '.workflow_runs[] | [.head_sha, .status, .conclusion, .html_url] | @tsv'
    $manque = $null
    foreach ($ligne in (Lancer gh @('api', $adresse, '--jq', $champs) -Lecture -SiAbsent)) {
        $tete, $etat, $conclusion, $page = $ligne -split "`t"
        if ((Lancer gh @('api', "repos/$depot/git/commits/$tete", '--jq', '.tree.sha') -Lecture)[0] -ne $contenu) { continue }
        if ($conclusion -eq 'success') { Verifier $true "les applis passent leurs contrôles avec ce socle : $page"; return }
        # Un essai annulé ou manqué puis relancé : une réussite sur ce contenu, plus ancienne ou plus récente, suffit.
        if (-not $manque) { $manque = "$(if ($etat -eq 'completed') { "a fini par « $conclusion »" } else { "n'est pas fini" }) : $page" }
    }
    if ($manque) { Write-Warning "L'essai des applis avec ce socle $manque"; return }
    Write-Warning ("Aucun essai des applis avec ce socle, et une version publiée ne se reprend pas. Pour le lancer : " +
        "gh workflow run `"Essai des applis`" --ref $branche")
}

# Ce que le tag ferait sortir sans que personne l'ait essayé : les commits venus après le dernier essai à blanc, ou après
# la dernière version d'essai de ce numéro. Une version d'essai est elle-même l'essai : rien à comparer. Ne refuse
# jamais : une PR de documentation ne demande pas un nouvel essai, c'est à toi d'en juger.
function Comparer-AvecLEssai([string]$depot, [string]$branche, [string]$sha) {
    if ($essai) { return }
    if (Test-Path -LiteralPath (Join-Path $racine 'socle\coeur\Cargo.toml')) { Lire-EssaiDuSocle $depot $branche $sha; return }
    if (-not (Test-Path -LiteralPath (Join-Path $racine '.github\workflows\release.yml') -PathType Leaf)) { return }
    $adresse = "repos/$depot/actions/workflows/release.yml/runs?branch=$branche&event=workflow_dispatch&status=success&per_page=1"
    $essayes = New-Object Collections.Generic.List[string]
    # Des parenthèses, pas @() : Lancer rend sa liste d'un bloc.
    foreach ($trouve in (Lancer gh @('api', $adresse, '--jq', '.workflow_runs[].head_sha') -Lecture -SiAbsent)) { $essayes.Add($trouve) }
    foreach ($nomDeTag in (Lancer git @('tag', '--list', "$tag-essai.*"))) {
        $essayes.Add((Lancer git @('rev-list', '-n', '1', $nomDeTag))[0])
    }
    $dernier = $null
    $enPlus = 0
    foreach ($essaye in $essayes) {
        # Un commit que ce clone ne connaît pas ne se compare pas.
        $compte = Lancer git @('rev-list', '--count', "$essaye..$sha") -PeutEchouer
        if ($null -eq $compte) { continue }
        if ($null -eq $dernier -or [int]$compte[0] -lt $enPlus) { $dernier = $essaye; $enPlus = [int]$compte[0] }
    }
    if ($null -eq $dernier) {
        Write-Warning ("Aucun essai trouvé pour $tag : ni essai à blanc réussi sur $branche (gh workflow run Release --ref $branche), " +
            'ni version d''essai. Personne n''a lancé l''exe que ce tag ferait sortir.')
        return
    }
    if ($enPlus -eq 0) { Verifier $true 'ce commit est celui du dernier essai'; return }
    Write-Warning "$enPlus commit(s) depuis le dernier essai : le tag les ferait sortir sans que personne les ait essayés. Pour les lire :"
    Write-Host "    git log --oneline $dernier..$sha"
}

function Poser-Tag {
    [CmdletBinding(SupportsShouldProcess)]
    param([string]$depot, [int]$attente)
    Write-Host "Contrôles avant le tag $tag"
    $branche = (Lancer gh @('api', "repos/$depot", '--jq', '.default_branch') -Lecture)[0]
    $courante = (Lancer git @('rev-parse', '--abbrev-ref', 'HEAD'))[0]
    Verifier ($courante -eq $branche) "branche courante : $courante (attendue : $branche)"
    Verifier ((Lancer git @('status', '--porcelain')).Count -eq 0) 'aucune modification en cours'
    $null = Lancer git @('fetch', '--quiet', 'origin', $branche) -Lecture
    $sha = (Lancer git @('rev-parse', 'HEAD'))[0]
    $distant = (Lancer git @('rev-parse', "origin/$branche"))[0]
    Verifier ($sha -eq $distant) "$branche local identique à GitHub ($sha)"
    if ($Commit) { Verifier ($sha -like "$Commit*") "$branche est encore au commit $Commit, celui qui a été contrôlé" }
    $versionLue = Lire-Version
    Verifier ($versionLue -eq $Version) "version du dépôt : $versionLue"
    Verifier-NoteDeVersion
    if ($null -ne (Lire-CommitDuTag $depot)) {
        throw "Arrêt : le tag $tag est déjà sur GitHub. Pour reprendre son suivi : .\tools\publier.ps1 -Version $Version -Suivre"
    }
    Verifier $true "tag $tag absent de GitHub"
    Verifier ($null -eq (Lancer git @('rev-parse', '--quiet', '--verify', "refs/tags/$tag") -PeutEchouer)) "tag $tag absent en local"
    $tests = @(Lancer gh @('api', "repos/$depot/commits/$sha/check-runs?per_page=100", '--jq', '.check_runs[] | @json') -Lecture |
            ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.name -eq 'tests' } | ForEach-Object { "$($_.conclusion)" })
    Verifier ($tests.Count -gt 0 -and @($tests | Where-Object { $_ -ne 'success' }).Count -eq 0) "check « tests » réussi sur $sha"

    Comparer-AvecLEssai $depot $branche $sha
    Afficher-AvantLeTag

    if (-not $PSCmdlet.ShouldProcess("$depot, commit $sha", "Poser et pousser le tag $tag")) {
        Write-Host "Pour poser le tag sur ce commit et sur aucun autre : .\tools\publier.ps1 -Version $Version -Commit $sha"
        return
    }
    if (-not (Confirmer-Version "Poser et pousser le tag $tag sur $sha de $depot")) { return }

    $null = Lancer git @('tag', '-a', $tag, '-m', "Version $Version", $sha)
    try { $null = Lancer git @('push', 'origin', "refs/tags/$tag") }
    catch {
        # Une coupure pendant le push ne dit pas si GitHub a reçu le tag : on le lit, on ne repousse pas à l'aveugle.
        throw ("$($_.Exception.Message) Le tag $tag est posé en local ; GitHub l'a peut-être reçu. Relance avec -Suivre, qui le lit. " +
            "S'il n'y est pas : git push origin refs/tags/$tag, puis -Suivre.")
    }
    Write-Host "Tag $tag poussé sur $sha. Si le suivi se coupe : .\tools\publier.ps1 -Version $Version -Suivre"
    Suivre-Tag $depot $sha $attente
}

# Suit les runs du tag jusqu'au dernier, puis affiche le brouillon. Lecture seule.
function Suivre-Tag([string]$depot, [string]$sha, [int]$attente) {
    Write-Host "Suivi des runs de $tag (au plus $attente min)."

    # Les runs du tag : ceux dont head_branch est le tag, sur son commit (les runs de la branche ont le même SHA).
    $limite = (Get-Date).AddMinutes($attente)
    $premier = $null
    while ($true) {
        $runs = @(Lancer gh @('api', "repos/$depot/actions/runs?head_sha=$sha&event=push&per_page=50", '--jq', '.workflow_runs[] | @json') -Lecture |
                ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.head_branch -eq $tag })
        if ($runs.Count -gt 0 -and $null -eq $premier) { $premier = Get-Date }
        $enCours = @($runs | Where-Object { $_.status -ne 'completed' })
        # 30 s après le premier run vu, tous les workflows du tag ont eu le temps d'apparaître.
        if ($null -ne $premier -and $enCours.Count -eq 0 -and ((Get-Date) - $premier).TotalSeconds -ge 30) { break }
        if ((Get-Date) -gt $limite) {
            throw "Runs du tag pas terminés après $attente min. Le tag reste en place ; suivi : gh run list --repo $depot --branch $tag"
        }
        Start-Sleep -Seconds 15
    }
    foreach ($run in $runs) { Write-Host "  $($run.name) : $($run.conclusion)  $($run.html_url)" }
    $echecs = @($runs | Where-Object { $_.conclusion -notin @('success', 'skipped', 'neutral') })
    if ($echecs.Count -gt 0) {
        throw 'Un run du tag a échoué. Le tag reste en place (on ne le déplace pas) : correctif par une PR, puis le numéro suivant.'
    }

    $release = Lire-Release $depot
    if ($null -eq $release) { throw "Aucune release trouvée pour $tag après des runs réussis." }
    # Avec -Suivre, la release a pu être publiée entre-temps.
    Write-Host "$(if ($release.draft) { 'Brouillon' } else { 'Déjà publiée' }) : $($release.html_url)"
    foreach ($fichier in $release.assets) { Write-Host ("  {0}  {1:N0} octets" -f $fichier.name, $fichier.size) }
    if (-not $release.draft) { return }
    Write-Host "Relis-le, puis : .\tools\publier.ps1 -Version $Version -Publier$(if (-not $essai) { ' (avec -Prerelease pour l''essayer d''abord)' })"
}

# Les chemins que l'appli livre exprès hors de fichiers.txt, déclarés dans tools\zip-en-plus.txt : un par ligne, depuis
# le dossier du zip. Rien si le fichier n'existe pas. Ces chemins ne servent qu'à comparer, jamais à écrire un fichier.
function Lire-ZipEnPlus([string]$fichier) {
    if (-not (Test-Path -LiteralPath $fichier -PathType Leaf)) { return }
    $chemins = New-Object Collections.Generic.List[string]
    foreach ($ligne in [IO.File]::ReadAllLines($fichier, [Text.Encoding]::UTF8)) {
        $texte = $ligne.Trim().TrimStart([char]0xFEFF)
        if (-not $texte -or $texte.StartsWith('#')) { continue }
        $chemin = $texte.Replace('\', '/')
        if ($chemin -match '^/|:|[*?<>|"]|(^|/)\.{1,2}(/|$)|//|/$' -or $chemin -ieq 'fichiers.txt') {
            throw "tools\zip-en-plus.txt : « $texte » n'est pas un chemin simple, écrit depuis le dossier du zip."
        }
        $chemins.Add($chemin)
    }
    return $chemins.ToArray()
}

# Pourquoi le zip de l'appli est à plat, sans dossier : tools\zip-a-plat.txt le déclare, et son texte dit quelle
# ancienne version l'exige. Vide si le fichier n'existe pas : le zip range alors tout dans un dossier.
function Lire-ZipAPlat([string]$fichier) {
    if (-not (Test-Path -LiteralPath $fichier -PathType Leaf)) { return '' }
    $raison = ([IO.File]::ReadAllText($fichier, [Text.Encoding]::UTF8) -replace '(?m)^[\s#]+' -replace '\s+', ' ').Trim()
    if (-not $raison) { throw 'tools\zip-a-plat.txt est vide : écris-y pourquoi le zip n''a pas de dossier.' }
    return $raison
}

# Le zip d'une appli : un seul dossier, des fichiers à sa racine, et fichiers.txt qui les liste tous (l'installation et
# les mises à jour copient exactement cette liste). Avec $aPlat, la raison que rend Lire-ZipAPlat : les mêmes fichiers,
# sans ce dossier. Renvoie le chemin de l'exe extrait sous -dans.
function Verifier-Zip([string]$zip, [string]$dans, [string[]]$enPlus = @(), [string]$aPlat = '') {
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $nomZip = Split-Path -Leaf $zip
    # Dans le zip, un fichier s'écrit « dossier/fichier », ou « fichier » seul s'il est à plat.
    $niveaux = if ($aPlat) { 1 } else { 2 }
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        # Compress-Archive de Windows PowerShell 5.1 écrit des barres obliques inverses.
        $tous = @($archive.Entries | Where-Object { $_.Name })
        $chemins = @($tous | ForEach-Object { $_.FullName.Replace('\', '/') })
        $racines = @($chemins | ForEach-Object { ($_ -split '/')[0] } | Sort-Object -Unique)
        # Ce que l'appli déclare livrer en plus : écarté des contrôles qui suivent, et jamais extrait.
        $declares = @($tous | Where-Object { $enPlus -contains (($_.FullName.Replace('\', '/') -split '/', $niveaux) | Select-Object -Last 1) })
        $entrees = @($tous | Where-Object { $declares -notcontains $_ })
        $sansSousDossier = @($entrees | Where-Object { ($_.FullName.Replace('\', '/') -split '/').Count -ne $niveaux }).Count -eq 0
        if ($aPlat) {
            Verifier $sansSousDossier "$nomZip : à plat, sans dossier (tools\zip-a-plat.txt : $aPlat)"
        }
        else {
            Verifier ($racines.Count -eq 1 -and $sansSousDossier -and $racines[0] -notin '.', '..') "$nomZip : un seul dossier, sans sous-dossier"
        }
        if ($declares.Count -gt 0) { Verifier $true "$nomZip : $($declares.Count) fichier(s) livré(s) en plus, déclaré(s) dans tools\zip-en-plus.txt" }
        # Jamais « ForEach-Object Name » : sous -WhatIf, cette forme est sautée et la liste serait vide.
        $presents = @($entrees | ForEach-Object { $_.Name })
        $liste = @($entrees | Where-Object { $_.Name -eq 'fichiers.txt' })
        Verifier ($liste.Count -eq 1) "$nomZip contient fichiers.txt"
        $lecteur = New-Object IO.StreamReader($liste[0].Open(), [Text.Encoding]::UTF8)
        try { $annonces = @($lecteur.ReadToEnd() -split '\r?\n' | Where-Object { $_ }) }
        finally { $lecteur.Dispose() }
        $absents = @($annonces | Where-Object { $presents -notcontains $_ })
        $enTrop = @($presents | Where-Object { $_ -ne 'fichiers.txt' -and $annonces -notcontains $_ })
        Verifier ($absents.Count -eq 0) ("$nomZip : rien ne manque de fichiers.txt $($absents -join ', ')").TrimEnd()
        Verifier ($enTrop.Count -eq 0) ("$nomZip : rien en plus de fichiers.txt $($enTrop -join ', ')").TrimEnd()
        # L'exe porte le nom du dossier, ou celui d'un zip à plat, sans la version.
        $nomAvecVersion = if ($aPlat) { [IO.Path]::GetFileNameWithoutExtension($nomZip) } else { $racines[0] }
        $exe = "$($nomAvecVersion -replace '-\d+\.\d+\.\d+(-essai\.\d+)?$').exe"
        Verifier ($presents -contains $exe) "$nomZip contient $exe"
        $null = New-Item -ItemType Directory -Path $dans -Force -WhatIf:$false
        # Le nom seul de chaque entrée : rien ne s'écrit hors de ce dossier.
        foreach ($entree in $entrees) {
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entree, (Join-Path $dans $entree.Name), $true)
        }
    }
    finally { $archive.Dispose() }
    return Join-Path $dans $exe
}

# 0 si Windows accepte le manifeste de l'exe (ou s'il n'en a pas), sinon son code d'erreur : 14001 est celui d'un exe
# qui refusera de démarrer. Rien n'est exécuté.
function Lire-ErreurManifeste([string]$exe) {
    if (-not ('Aria.Manifeste' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace Aria {
    public static class Manifeste {
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct ACTCTX {
            public int cbSize; public uint dwFlags; public string lpSource; public ushort wProcessorArchitecture;
            public ushort wLangId; public string lpAssemblyDirectory; public IntPtr lpResourceName;
            public string lpApplicationName; public IntPtr hModule;
        }
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern IntPtr CreateActCtxW(ref ACTCTX contexte);
        [DllImport("kernel32.dll")]
        static extern void ReleaseActCtx(IntPtr poignee);
        public static int Controler(string exe) {
            ACTCTX c = new ACTCTX();
            c.cbSize = Marshal.SizeOf(typeof(ACTCTX));
            c.dwFlags = 0x008;
            c.lpSource = exe;
            c.lpResourceName = new IntPtr(1);
            IntPtr poignee = CreateActCtxW(ref c);
            if (poignee == new IntPtr(-1)) {
                int code = Marshal.GetLastWin32Error();
                return (code == 1812 || code == 1813 || code == 1814) ? 0 : code;
            }
            ReleaseActCtx(poignee);
            return 0;
        }
    }
}
'@
    }
    return [Aria.Manifeste]::Controler($exe)
}

# L'exe tel qu'il sera téléchargé : manifeste accepté, et avec -Secrets, lancé dans un profil jetable.
function Essayer-Exe([string]$exe, [bool]$lancer) {
    $nom = Split-Path -Leaf $exe
    $code = Lire-ErreurManifeste $exe
    Verifier ($code -eq 0) "Windows accepte le manifeste de $nom (code $code)"
    if (-not $lancer) {
        Write-Warning "$nom n'a pas été lancé : ajoute -Secrets (les noms des secrets de l'appli, ou @()) pour l'essayer."
        return
    }
    # L'essai écrit dans son profil jetable, -WhatIf compris : il ne publie rien.
    $WhatIfPreference = $false
    & (Join-Path $PSScriptRoot 'essai-profil.ps1') -Exe $exe -Secrets $Secrets
    Verifier $true "$nom démarre sans plantage et se ferme à la demande, dans un profil jetable"
}

# Le brouillon d'une appli porte son zip, ce que déclare tools\release-en-plus.txt, et rien d'autre (les .sha256
# sont contrôlés avec leur fichier).
function Verifier-ListeJointe([string[]]$livres, [string]$zipAppli, [string[]]$enPlus) {
    Verifier ($livres -contains $zipAppli) "le zip de l'appli est joint : $zipAppli"
    $absents = @($enPlus | Where-Object { $livres -notcontains $_ })
    Verifier ($absents.Count -eq 0) ("rien ne manque de tools\release-en-plus.txt $($absents -join ', ')").TrimEnd()
    $inconnus = @($livres | Where-Object { $_ -ne $zipAppli -and $enPlus -notcontains $_ })
    Verifier ($inconnus.Count -eq 0) ("aucun fichier joint sans être déclaré $($inconnus -join ', ')").TrimEnd()
}

# Juge les checks d'un commit (objets de l'API check-runs : name, status, conclusion, id), sans rien lire ni écrire.
# Attendus : « squelettes » si $avecSquelettes, au moins une analyse CodeQL (« analyse (…) ») si $avecCodeql, et le
# check « CodeQL » des résultats s'il est là. Rend Fini (tout est là et terminé), Echecs et Manquants.
function Juger-ChecksDuTag([object[]]$checks, [bool]$avecSquelettes, [bool]$avecCodeql) {
    # Un check relancé a plusieurs passages : seul le plus récent (id le plus grand) compte.
    $derniers = @{}
    foreach ($check in @($checks)) {
        $nom = "$($check.name)"
        if (-not $derniers.ContainsKey($nom) -or [long]$check.id -gt [long]$derniers[$nom].id) { $derniers[$nom] = $check }
    }
    $retenus = New-Object Collections.Generic.List[object]
    $manquants = New-Object Collections.Generic.List[string]
    if ($avecSquelettes) {
        if ($derniers.ContainsKey('squelettes')) { $retenus.Add($derniers['squelettes']) } else { $manquants.Add('squelettes') }
    }
    if ($avecCodeql) {
        $analyses = @($derniers.Keys | Where-Object { $_ -like 'analyse (*' } | Sort-Object)
        if ($analyses.Count -eq 0) { $manquants.Add('analyse CodeQL') }
        foreach ($nom in $analyses) { $retenus.Add($derniers[$nom]) }
        if ($derniers.ContainsKey('CodeQL')) { $retenus.Add($derniers['CodeQL']) }
    }
    $echecs = New-Object Collections.Generic.List[string]
    $enCours = 0
    foreach ($check in $retenus) {
        if ("$($check.status)" -ne 'completed') { $enCours++; continue }
        # Le check « CodeQL » des résultats finit « neutral » quand il n'a rien à dire ; les analyses, elles, réussissent.
        $permises = if ("$($check.name)" -eq 'CodeQL') { @('success', 'neutral') } else { @('success') }
        if ($permises -notcontains "$($check.conclusion)") { $echecs.Add("$($check.name) : $($check.conclusion)") }
    }
    return [pscustomobject]@{
        Fini      = ($manquants.Count -eq 0 -and $enCours -eq 0)
        Echecs    = $echecs.ToArray()
        Manquants = $manquants.ToArray()
        Retenus   = $retenus.ToArray()
    }
}

# Attend les checks du commit du tag que le ruleset n'exige pas, au plus $attente minutes, et arrête tout sans eux.
function Attendre-ChecksDuTag([string]$depot, [int]$attente) {
    $sha = Lire-CommitDuTag $depot
    if ($null -eq $sha) { throw "Arrêt : le tag $tag n'est pas sur GitHub." }
    $avecSquelettes = Test-Path -LiteralPath (Join-Path $racine '.github\workflows\squelettes.yml') -PathType Leaf
    $avecCodeql = Test-Path -LiteralPath (Join-Path $racine '.github\workflows\codeql.yml') -PathType Leaf
    if (-not $avecSquelettes -and -not $avecCodeql) {
        Verifier $true "aucun check à attendre en plus de « tests » sur $sha (ni squelettes.yml ni codeql.yml)"
        return
    }
    Write-Host "Checks du commit du tag ($sha), au plus $attente min"
    $limite = (Get-Date).AddMinutes($attente)
    while ($true) {
        $checks = @(Lancer gh @('api', "repos/$depot/commits/$sha/check-runs?per_page=100", '--jq', '.check_runs[] | @json') -Lecture |
                ForEach-Object { $_ | ConvertFrom-Json })
        $jugement = Juger-ChecksDuTag $checks $avecSquelettes $avecCodeql
        if ($jugement.Echecs.Count -gt 0) {
            throw "Check en échec sur $sha : $($jugement.Echecs -join ', '). Rien n'est publié : correctif par une PR, puis le numéro suivant."
        }
        if ($jugement.Fini) { break }
        if ((Get-Date) -gt $limite) {
            $attendus = @($jugement.Manquants) + @($jugement.Retenus | Where-Object { "$($_.status)" -ne 'completed' } | ForEach-Object { "$($_.name)" })
            throw "Checks pas finis après $attente min : $($attendus -join ', '). Rien n'est publié ; relance quand ils le sont."
        }
        Start-Sleep -Seconds 20
    }
    foreach ($check in $jugement.Retenus) { Verifier $true "$($check.name) : $($check.conclusion) sur $sha" }
}

# Ce qu'il reste à faire d'une release : « publier » son brouillon, ou « rendre courante » sa préversion déjà publiée.
# $null sinon : une version publiée ne change plus.
function Juger-Release($release, [bool]$enPreversion) {
    if ($release.draft) { return 'publier' }
    if ($release.prerelease -and -not $enPreversion) { return 'rendre courante' }
    return $null
}

function Publier-Release {
    [CmdletBinding(SupportsShouldProcess)]
    param([string]$depot, [bool]$forcerPreversion, [bool]$lancerExe)
    Write-Host "Contrôles avant la publication de $tag"
    $release = Lire-Release $depot
    Verifier ($null -ne $release) "release $tag trouvée"
    $preversion = $essai -or $forcerPreversion
    $geste = Juger-Release $release $preversion
    Verifier ($null -ne $geste) "elle est encore en brouillon$(if (-not $preversion) { ', ou publiée en préversion' })"
    if ($AttendreChecks) { Attendre-ChecksDuTag $depot $AttenteMinutes }
    $noms = @($release.assets | ForEach-Object { $_.name })
    $livres = @($noms | Where-Object { $_ -notlike '*.sha256' })
    Verifier ($livres.Count -gt 0) "fichiers joints : $($noms -join ', ')"
    # Le zip d'une appli porte le nom de son dépôt. Le modèle, lui, ne livre que le paquet de son socle.
    $zipAppli = ''
    if (-not (Test-Path -LiteralPath (Join-Path $racine 'socle\coeur\Cargo.toml'))) {
        $zipAppli = "$(($depot -split '/')[-1])-$Version.zip"
        $enPlus = @()
        if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'release-en-plus.txt')) {
            $enPlus = @(& (Join-Path $PSScriptRoot 'release-en-plus.ps1') -Version $Version)
        }
        Verifier-ListeJointe $livres $zipAppli $enPlus
    }

    $dossier = Join-Path $racine ".work\publier\$tag"
    if (Test-Path -LiteralPath $dossier) { Remove-Item -LiteralPath $dossier -Recurse -Force -WhatIf:$false }
    $null = New-Item -ItemType Directory -Path $dossier -Force -WhatIf:$false
    # --clobber : un nouvel essai réécrit les fichiers d'un téléchargement coupé, dans ce dossier vidé juste avant.
    $null = Lancer gh @('release', 'download', $tag, '--repo', $depot, '--dir', $dossier, '--clobber') -Lecture
    foreach ($nom in $livres) {
        Verifier ($noms -contains "$nom.sha256") "$nom a son .sha256"
        $attendu = ([IO.File]::ReadAllText((Join-Path $dossier "$nom.sha256")).Trim() -split '\s+')[0]
        $calcule = (Get-FileHash -LiteralPath (Join-Path $dossier $nom) -Algorithm SHA256).Hash
        Verifier ($calcule -eq $attendu) "empreinte de $nom recalculée : $($calcule.ToLowerInvariant())"
        $null = Lancer gh @('attestation', 'verify', (Join-Path $dossier $nom), '--repo', $depot) -Lecture
        Verifier $true "attestation de provenance de $nom"
        # Seul le zip de l'appli s'inspecte : un autre zip joint en plus a son empreinte et son attestation.
        if ($nom -eq $zipAppli) {
            $livresEnPlus = @(Lire-ZipEnPlus (Join-Path $PSScriptRoot 'zip-en-plus.txt'))
            $aPlat = Lire-ZipAPlat (Join-Path $PSScriptRoot 'zip-a-plat.txt')
            $exe = Verifier-Zip (Join-Path $dossier $nom) (Join-Path $dossier 'contenu') $livresEnPlus $aPlat
            Essayer-Exe $exe $lancerExe
        }
    }

    $action = if ($preversion) { 'Publier en préversion (aucun utilisateur prévenu)' }
    elseif ($geste -eq 'publier') { 'Publier : les utilisateurs seront prévenus' }
    else { 'Passer la préversion en version courante : les utilisateurs seront prévenus' }
    if (-not $PSCmdlet.ShouldProcess("$depot, release $tag", $action)) { return }
    if (-not (Confirmer-Version "$action ($depot, release $tag)")) { return }

    $options = @('release', 'edit', $tag, '--repo', $depot)
    if ($geste -eq 'rendre courante') { $options += '--prerelease=false', '--latest' }
    else { $options += '--draft=false' }
    if ($preversion) { $options += '--prerelease' }
    $null = Lancer gh $options

    # GitHub agit avec un délai, relectures de plus en plus espacées.
    $delais = 5, 10, 15, 30
    foreach ($delai in $delais) {
        Start-Sleep -Seconds $delai
        $publiee = $null
        $latestOk = $false
        # La publication est partie : une lecture ratée laisse sa chance à la suivante, et le message final dit quoi faire.
        try {
            $publiee = Lire-Release $depot
            $derniere = if ($preversion) { $null } else { (Lancer gh @('api', "repos/$depot/releases/latest", '--jq', '.tag_name') -Lecture -SiAbsent) }
            # @() : sorti d'un « if », un tableau d'un seul nom redevient une chaîne, et [0] n'en rendrait que la première lettre.
            $latestOk = $preversion -or @($derniere)[0] -eq $tag
        }
        catch { Write-Warning $_.Exception.Message }
        if ($null -ne $publiee -and -not $publiee.draft -and $latestOk) { break }
        Write-Host '  GitHub ne la montre pas encore publiée, nouvelle lecture…'
    }
    if ($null -eq $publiee -or $publiee.draft -or -not $latestOk) {
        throw "Publication demandée, mais toujours pas lue publiée. Ne republie pas : vérifie avec « gh release view $tag --repo $depot »."
    }
    Verifier $true "release $tag publiée$(if ($preversion) { ' en préversion' } else { ', releases/latest pointe sur elle' })"
    Write-Host $publiee.html_url
}

Push-Location -LiteralPath $racine
try {
    $depot = (Lancer gh @('repo', 'view', '--json', 'nameWithOwner', '--jq', '.nameWithOwner') -Lecture)[0]
    Write-Host "Dépôt : $depot ($racine)"
    if ($Publier) { Publier-Release $depot $Prerelease.IsPresent $PSBoundParameters.ContainsKey('Secrets') }
    elseif ($Suivre) {
        $sha = Lire-CommitDuTag $depot
        if ($null -eq $sha) { throw "Arrêt : le tag $tag n'est pas sur GitHub, il n'y a rien à suivre." }
        Suivre-Tag $depot $sha $AttenteMinutes
    }
    else { Poser-Tag $depot $AttenteMinutes }
}
finally {
    Pop-Location
}
