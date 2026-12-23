<#
.SYNOPSIS
Libère la place que prennent les compilations d'un dépôt Aria, ou de tous les dépôts Aria d'un dossier : seulement ce
qui se reconstruit. Avec -ArbresDeTravail, retire plutôt les arbres de travail de git qui sont finis.

.DESCRIPTION
Ce qui est supprimé, et seulement cela :
  - les dossiers de compilation de Rust : un dossier « target » que Cargo a marqué d'un CACHEDIR.TAG ;
  - .work\sortie, .work\en-plus et .work\release : l'exe, les fichiers en plus et le zip, que build.ps1 et empaqueter.ps1 refont ;
  - interface\dist et socle\interface\rendu\dist : l'interface compilée, refaite au build.

Ce qui reste : le code, node_modules (refait par npm ci, mais long à retélécharger), les états d'avant gardés dans
.work (protection-avant-*.json, vitrine-avant-*.json), les arbres de travail des sessions (.claude\worktrees) et tout
ce que le script ne reconnaît pas. Il ne suit jamais une jonction ni un lien, et ne sort jamais du dépôt.

Avec -ArbresDeTravail, il laisse les compilations du dépôt et regarde ses arbres de travail (« git worktree list »), où
qu'ils soient. Il retire ceux qui sont finis, par « git worktree remove » sans --force ; leur branche locale reste. Au
moindre doute, l'arbre est gardé et la raison est dite. Pour partir, un arbre de travail :
  - n'est ni l'arbre principal, ni celui d'où tu lances le script, ni un arbre verrouillé ;
  - n'a rien en attente, fichiers non suivis compris, ni fusion ni rebasage en cours ;
  - n'a, parmi les fichiers ignorés par git, que ce qui se refait : compilations, node_modules, sorties du build ;
  - a sa tête dans la branche par défaut, ou exactement celle de la PR fusionnée de sa branche (lue par gh) ;
  - ne contient ni lien ni jonction, n'a pas servi depuis deux jours, et aucun programme ne s'en sert.

Le script montre ce qu'il supprimerait et la place gagnée, puis demande ton accord. Rien ne part sans lui.

    .\tools\nettoyer.ps1                                ce dépôt
    .\tools\nettoyer.ps1 -Montrer                       essai à blanc : la liste et la place, sans rien supprimer
    .\tools\nettoyer.ps1 -Dossier $env:USERPROFILE\Desktop   tous les dépôts Aria-* de ce dossier
    .\tools\nettoyer.ps1 -ArbresDeTravail -Montrer      les arbres de travail : ceux qui partiraient, ceux qui restent

La prochaine compilation sera plus longue : Cargo refait tout ce qu'il avait gardé.
#>
[CmdletBinding()]
param(
    # Un dossier qui contient des dépôts Aria-* (le Bureau) : chacun est nettoyé. Sans lui, le dépôt de ce script.
    [ValidateScript({ Test-Path -LiteralPath $_ -PathType Container })]
    [string]$Dossier,
    # Retire les arbres de travail finis, au lieu des compilations.
    [switch]$ArbresDeTravail,
    # Essai à blanc : la liste et la place gagnée, sans rien supprimer ni demander.
    [switch]$Montrer,
    # Supprime sans demander (pour les tests et les tâches planifiées).
    [switch]$SansDemander
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Les dossiers refaits par le build, relatifs à la racine d'un dépôt.
$refaits = @('.work\sortie', '.work\en-plus', '.work\release', 'interface\dist', 'socle\interface\rendu\dist')

# Un dossier qui est une jonction ou un lien : jamais suivi, jamais supprimé.
function Est-Lien([IO.FileSystemInfo]$element) {
    return [bool]($element.Attributes -band [IO.FileAttributes]::ReparsePoint)
}

# La taille d'un dossier, sans suivre les jonctions qu'il contiendrait.
function Mesurer-Dossier([string]$chemin) {
    $total = [long]0
    $aVoir = New-Object Collections.Generic.Stack[string]
    $aVoir.Push($chemin)
    while ($aVoir.Count -gt 0) {
        $courant = $aVoir.Pop()
        foreach ($element in @(Get-ChildItem -LiteralPath $courant -Force -ErrorAction SilentlyContinue)) {
            if (Est-Lien $element) { continue }
            if ($element.PSIsContainer) { $aVoir.Push($element.FullName) }
            else { $total += $element.Length }
        }
    }
    return $total
}

# Les dossiers de compilation de Rust d'un dépôt : « target » avec un CACHEDIR.TAG, jusqu'à quatre niveaux, sans
# entrer dans node_modules, .git, .claude (les copies de travail des sessions, peut-être en pleine compilation), ni
# dans un target déjà trouvé.
function Trouver-Target([string]$racine) {
    $trouves = New-Object Collections.Generic.List[string]
    $aVoir = New-Object Collections.Generic.Queue[object]
    $aVoir.Enqueue(@($racine, 0))
    while ($aVoir.Count -gt 0) {
        $courant, $profondeur = $aVoir.Dequeue()
        foreach ($element in @(Get-ChildItem -LiteralPath $courant -Directory -Force -ErrorAction SilentlyContinue)) {
            if ((Est-Lien $element) -or $element.Name -in 'node_modules', '.git', '.claude') { continue }
            if ($element.Name -eq 'target' -and (Test-Path -LiteralPath (Join-Path $element.FullName 'CACHEDIR.TAG') -PathType Leaf)) {
                $trouves.Add($element.FullName)
            }
            elseif ($profondeur -lt 4) {
                $aVoir.Enqueue(@($element.FullName, ($profondeur + 1)))
            }
        }
    }
    return , $trouves.ToArray()
}

# Ce qui se supprimerait dans un dépôt : chemin et taille.
function Lister-ASupprimer([string]$racine) {
    $candidats = New-Object Collections.Generic.List[string]
    foreach ($t in (Trouver-Target $racine)) { $candidats.Add($t) }
    foreach ($relatif in $refaits) {
        $chemin = Join-Path $racine $relatif
        if (Test-Path -LiteralPath $chemin -PathType Container) { $candidats.Add($chemin) }
    }
    $racinePleine = [IO.Path]::GetFullPath($racine).TrimEnd('\') + '\'
    foreach ($chemin in $candidats) {
        $element = Get-Item -LiteralPath $chemin -Force
        # Ni jonction, ni chemin qui sortirait du dépôt.
        if ((Est-Lien $element) -or -not [IO.Path]::GetFullPath($chemin).StartsWith($racinePleine, [StringComparison]::OrdinalIgnoreCase)) {
            continue
        }
        [pscustomobject]@{ Depot = Split-Path -Leaf $racine; Chemin = $chemin; Octets = (Mesurer-Dossier $chemin) }
    }
}

function Lisible([long]$octets) {
    if ($octets -ge 1GB) { return '{0:N1} Go' -f ($octets / 1GB) }
    if ($octets -ge 1MB) { return '{0:N0} Mo' -f ($octets / 1MB) }
    return '{0:N0} Ko' -f ($octets / 1KB)
}

# ----- Les arbres de travail (-ArbresDeTravail) -----

# Un arbre qui a servi depuis moins longtemps est peut-être celui d'une session ouverte.
$joursDeRepos = 2

# Les pauses, en secondes, avant de relire GitHub : trois pour tout le passage. Hors ligne, chaque arbre n'attend pas.
$pauses = New-Object Collections.Generic.Queue[int]
foreach ($secondes in 2, 5, 15) { $pauses.Enqueue($secondes) }

# Lance git dans un dossier : s'il a réussi, ses lignes, et ce qu'il dit sinon. Sans verrou facultatif : « git status »
# réécrirait l'index, et l'arbre passerait pour utilisé à l'instant. Avec les chemins longs : sans eux, un retrait
# s'arrête à mi-chemin sur un dossier de compilation profond.
function Lancer-Git([string]$ou, [string[]]$arguments) {
    $encodage = [Console]::OutputEncoding
    $ErrorActionPreference = 'Continue'
    try {
        [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
        $tout = @(git --no-optional-locks -C $ou -c core.longpaths=true -c core.fsmonitor=false @arguments 2>&1)
        $code = $LASTEXITCODE
    }
    finally { [Console]::OutputEncoding = $encodage }
    return [pscustomobject]@{
        Reussi = $code -eq 0
        Lignes = @($tout | Where-Object { $_ -isnot [Management.Automation.ErrorRecord] } | ForEach-Object { "$_" })
        Erreur = @($tout | Where-Object { $_ -is [Management.Automation.ErrorRecord] } | ForEach-Object { "$_" }) -join ' '
    }
}

# Interroge GitHub par gh, depuis un dépôt : ses lignes, ou $null s'il n'a pas répondu.
function Lire-GitHub([string]$depot, [string[]]$arguments) {
    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { return $null }
    Push-Location -LiteralPath $depot
    try {
        $ErrorActionPreference = 'Continue'
        while ($true) {
            $tout = @(& gh @arguments 2>&1)
            if ($LASTEXITCODE -eq 0) {
                return , @($tout | Where-Object { $_ -isnot [Management.Automation.ErrorRecord] -and "$_" } | ForEach-Object { "$_" })
            }
            if ($pauses.Count -eq 0) { return $null }
            $secondes = $pauses.Dequeue()
            Write-Host "  GitHub ne répond pas, nouvel essai dans $secondes s…"
            Start-Sleep -Seconds $secondes
        }
    }
    finally { Pop-Location }
}

# Les arbres de travail d'un dépôt. Git donne toujours l'arbre principal en premier.
function Lister-Arbre([string]$depot) {
    $lu = Lancer-Git $depot @('worktree', 'list', '--porcelain')
    if (-not $lu.Reussi) { Write-Warning "$depot : git ne donne pas ses arbres de travail ($($lu.Erreur))." }
    $principal = ''
    foreach ($bloc in ($lu.Lignes -join "`n") -split "`n`n+") {
        $lus = @{}
        foreach ($ligne in $bloc -split "`n") {
            $cle, $valeur = $ligne -split ' ', 2
            $lus[$cle] = "$valeur"
        }
        if (-not $lus['worktree']) { continue }
        $chemin = $lus['worktree'].Replace('/', '\')
        if (-not $principal) { $principal = $chemin }
        [pscustomobject]@{
            Depot = $principal; Chemin = $chemin; Tete = "$($lus['HEAD'])"; Branche = "$($lus['branch'])" -replace '\Arefs/heads/', ''
            Verrou = $lus['locked']; Admin = ''; Octets = [long]0; Programmes = @(); Preuve = ''
        }
    }
}

function Nommer-Arbre($arbre) {
    return "$($arbre.Chemin) [$(if ($arbre.Branche) { $arbre.Branche } else { 'tête détachée' })]"
}

# Les premiers noms, et le nombre des autres.
function Nommer-Fichier([string[]]$noms) {
    $texte = @($noms | Select-Object -First 5) -join ', '
    if ($noms.Count -gt 5) { $texte += " et $($noms.Count - 5) autre(s)" }
    return $texte
}

# Ce que git ignore et qui se refait : les compilations que ce script supprime ailleurs, les paquets posés par npm, ce que
# tauri-build génère, et les deux fichiers que le build et la liste des licences réécrivent à chaque fois.
function Est-Refait([string]$racine, [string]$relatif) {
    if ($relatif -in $refaits -or $relatif -in '.work\outils.txt', '.work\licences-rust.txt') { return $true }
    if ($relatif -match '(\A|\\)(interface\\dist|appli\\gen\\schemas|appli\\permissions\\autogenerated)\z') { return $true }
    $marque = @{ 'target' = 'CACHEDIR.TAG'; 'node_modules' = '.package-lock.json' }[(Split-Path -Leaf $relatif)]
    return $null -ne $marque -and (Test-Path -LiteralPath (Join-Path (Join-Path $racine $relatif) $marque) -PathType Leaf)
}

# Les fichiers ignorés qui ne se refont pas : « git worktree remove » les supprimerait sans un mot. Un lien se juge ailleurs.
function Lister-Irremplacable([string]$racine, [string[]]$ignores) {
    $aVoir = New-Object Collections.Generic.Stack[string]
    foreach ($relatif in $ignores) { $aVoir.Push($relatif.TrimEnd('/').Replace('/', '\')) }
    while ($aVoir.Count -gt 0) {
        $relatif = $aVoir.Pop()
        $element = Get-Item -LiteralPath (Join-Path $racine $relatif) -Force
        if ((Est-Lien $element) -or (Est-Refait $racine $relatif)) { continue }
        if ($element.PSIsContainer) {
            foreach ($enfant in $element.EnumerateFileSystemInfos()) { $aVoir.Push((Join-Path $relatif $enfant.Name)) }
        }
        else { $relatif }
    }
}

# Un arbre parcouru une seule fois, sans suivre aucun lien : sa taille, ses liens, ses programmes, sa dernière écriture.
function Parcourir-Arbre([string]$chemin) {
    $vu = [pscustomobject]@{
        Octets = [long]0; Dernier = [DateTime]::MinValue
        Liens = New-Object Collections.Generic.List[string]; Programmes = New-Object Collections.Generic.List[string]
    }
    $aVoir = New-Object Collections.Generic.Stack[IO.FileSystemInfo]
    $aVoir.Push((New-Object IO.DirectoryInfo $chemin))
    while ($aVoir.Count -gt 0) {
        $element = $aVoir.Pop()
        if (Est-Lien $element) { $vu.Liens.Add($element.FullName) }
        elseif ($element -is [IO.DirectoryInfo]) { foreach ($enfant in $element.EnumerateFileSystemInfos()) { $aVoir.Push($enfant) } }
        else {
            $vu.Octets += $element.Length
            if ($element.LastWriteTimeUtc -gt $vu.Dernier) { $vu.Dernier = $element.LastWriteTimeUtc }
            if ($element.Extension -in '.exe', '.dll', '.node') { $vu.Programmes.Add($element.FullName) }
        }
    }
    return $vu
}

# Pourquoi garder un arbre, d'après ce que le poste en dit : une raison, ou $null. Au moindre doute, une raison.
function Trouver-RaisonLocale($arbre) {
    $chemin = $arbre.Chemin
    if ($chemin -eq $arbre.Depot) { return 'c''est l''arbre principal' }
    if ($null -ne $arbre.Verrou) { return "verrouillé par « git worktree lock » $($arbre.Verrou)".TrimEnd() }
    if (-not (Test-Path -LiteralPath $chemin -PathType Container)) { return 'son dossier n''existe plus, « git worktree prune » l''oubliera' }

    # Le dépôt, le dossier que git tient pour cet arbre, une ligne vide si $chemin en est bien la racine, et sa tête. Un
    # arbre qui a perdu son fichier .git donnerait sinon l'état du dépôt où il est rangé.
    $lu = Lancer-Git $chemin @('rev-parse', '--path-format=absolute', '--git-common-dir', '--absolute-git-dir', '--show-cdup', 'HEAD')
    if (-not $lu.Reussi -or $lu.Lignes.Count -ne 4 -or $lu.Lignes[0] -eq $lu.Lignes[1] -or $lu.Lignes[2]) { return 'git ne le reconnaît pas' }
    $arbre.Admin = $lu.Lignes[1]
    if ($arbre.Admin -in $ici) { return 'tu lances ce script d''ici' }
    if ($lu.Lignes[3] -ne $arbre.Tete) { return 'sa tête vient de changer' }
    foreach ($trace in 'MERGE_HEAD', 'CHERRY_PICK_HEAD', 'REVERT_HEAD', 'BISECT_LOG', 'rebase-merge', 'rebase-apply', 'sequencer') {
        if (Test-Path -LiteralPath (Join-Path $arbre.Admin $trace)) { return "une opération de git y est en cours ($trace)" }
    }

    $etat = Lancer-Git $chemin @('status', '--porcelain', '-z', '--no-renames', '--untracked-files=all', '--ignored=matching', '--ignore-submodules=none')
    $suivis = Lancer-Git $chemin @('ls-files', '-v', '-z')
    if (-not $etat.Reussi -or -not $suivis.Reussi) { return "git ne lit pas son état ($($etat.Erreur)$($suivis.Erreur))" }
    $entrees = @(($etat.Lignes -join "`n") -split "`0" | Where-Object { $_ })
    $attente = @($entrees | Where-Object { -not $_.StartsWith('!! ') } | ForEach-Object { $_.Substring(3) })
    if ($attente.Count -gt 0) { return "changements en attente : $(Nommer-Fichier $attente)" }
    # « git status » tait les fichiers marqués --assume-unchanged (une minuscule) ou --skip-worktree (S), même changés.
    $tus = @(($suivis.Lignes -join "`n") -split "`0" | Where-Object { $_ -cmatch '\A[a-zS] ' } | ForEach-Object { $_.Substring(2) } |
            Where-Object { Test-Path -LiteralPath (Join-Path $chemin $_) })
    if ($tus.Count -gt 0) { return "fichiers que git a l'ordre de ne pas regarder : $(Nommer-Fichier $tus)" }

    try {
        $ignores = @($entrees | Where-Object { $_.StartsWith('!! ') } | ForEach-Object { $_.Substring(3) })
        $aPerdre = @(Lister-Irremplacable $chemin $ignores)
        if ($aPerdre.Count -gt 0) { return "fichiers ignorés par git, qui seraient perdus : $(Nommer-Fichier $aPerdre)" }
        $vu = Parcourir-Arbre $chemin
    }
    catch { return "illisible en partie ($($_.Exception.Message))" }
    # Git ne suit pas une jonction, mais il la laisse, avec un arbre à moitié retiré qu'il a oublié, et dit avoir réussi.
    if ($vu.Liens.Count -gt 0) { return "contient un lien ou une jonction : $(Nommer-Fichier $vu.Liens)" }
    foreach ($fichier in 'HEAD', 'index', 'logs\HEAD') {
        $date = [IO.File]::GetLastWriteTimeUtc((Join-Path $arbre.Admin $fichier))
        if ($date -gt $vu.Dernier) { $vu.Dernier = $date }
    }
    if ($vu.Dernier -gt [DateTime]::UtcNow.AddDays(-$joursDeRepos)) { return "a servi il y a moins de $joursDeRepos jours" }
    $arbre.Octets = $vu.Octets
    $arbre.Programmes = $vu.Programmes.ToArray()
    return $null
}

# Pourquoi garder un arbre, d'après sa fusion : une raison, ou $null, et l'arbre porte alors sa preuve. Après une fusion en
# squash, l'ascendance ne prouve rien : c'est la PR fusionnée de sa branche qui compte, si elle a exactement sa tête.
function Trouver-RaisonDeFusion($arbre) {
    $defaut = "$((Lancer-Git $arbre.Depot @('symbolic-ref', '--short', 'refs/remotes/origin/HEAD')).Lignes)" -replace '\Aorigin/', ''
    if (-not $defaut) { $defaut = "$(Lire-GitHub $arbre.Depot @('repo', 'view', '--json', 'defaultBranchRef', '--jq', '.defaultBranchRef.name'))" }
    if (-not $defaut) { return 'non vérifié : ni git ni gh ne donnent la branche par défaut' }
    if ((Lancer-Git $arbre.Depot @('merge-base', '--is-ancestor', $arbre.Tete, "refs/remotes/origin/$defaut")).Reussi) {
        $arbre.Preuve = "déjà dans origin/$defaut"
        return $null
    }
    if (-not $arbre.Branche) { return "non vérifié : sa tête n'est pas dans origin/$defaut, et il n'est sur aucune branche" }
    $lues = Lire-GitHub $arbre.Depot @('pr', 'list', '--head', $arbre.Branche, '--state', 'merged', '--json', 'number,headRefOid,baseRefName', '--jq', '.[] | @json')
    if ($null -eq $lues) { return 'non vérifié : gh ne dit pas si sa PR est fusionnée' }
    foreach ($ligne in $lues) {
        $pr = $ligne | ConvertFrom-Json
        if ($pr.headRefOid -eq $arbre.Tete -and $pr.baseRefName -eq $defaut) {
            $arbre.Preuve = "PR #$($pr.number) fusionnée"
            return $null
        }
    }
    return "non vérifié : aucune PR fusionnée dans $defaut n'a sa tête ($($arbre.Tete.Substring(0, 7)))"
}

# Retire un arbre : $null, ou pourquoi il est resté. Git oublie un arbre même quand il n'a pas pu tout supprimer : ce qui
# ferait échouer le retrait en route se contrôle donc avant.
function Retirer-Arbre($arbre) {
    # Il a pu servir pendant la question.
    $raison = Trouver-RaisonLocale $arbre
    if ($raison) { return $raison }
    # Windows refuse d'ouvrir en écriture un programme lancé ou une bibliothèque chargée. Rien n'est écrit.
    foreach ($programme in $arbre.Programmes) {
        try { [IO.File]::Open($programme, 'Open', 'Write', 'ReadWrite, Delete').Dispose() }
        catch { return "$programme est lancé, ou refuse d'être ouvert : ferme-le" }
    }
    # Il refuse aussi de renommer un dossier où un programme a un fichier ou son dossier courant ouvert. Par « git worktree
    # move » plutôt qu'un aller-retour : plus rien ne se rouvre sous l'ancien nom avant le retrait, et si tout s'arrête là,
    # git sait encore où est l'arbre.
    $provisoire = "$($arbre.Chemin).a-retirer-$([guid]::NewGuid().ToString('N').Substring(0, 8))"
    $deplace = Lancer-Git $arbre.Depot @('worktree', 'move', $arbre.Chemin, $provisoire)
    if (-not $deplace.Reussi) { return "un programme s'en sert sans doute (session, éditeur, console) : ferme-le. Git dit : $($deplace.Erreur)" }
    $retire = Lancer-Git $arbre.Depot @('worktree', 'remove', $provisoire)
    if (-not (Test-Path -LiteralPath $provisoire)) { return $null }
    if (-not (Test-Path -LiteralPath $arbre.Admin)) {
        return "git n'a pas tout supprimé ($($retire.Erreur)). Son contenu est fusionné : supprime toi-même ce qui reste dans $provisoire"
    }
    $raison = "git refuse de le retirer ($($retire.Erreur))"
    $remis = Lancer-Git $arbre.Depot @('worktree', 'move', $provisoire, $arbre.Chemin)
    if (-not $remis.Reussi) { $raison += ". Il s'appelle maintenant $provisoire : « git worktree move » le remet en place" }
    return $raison
}

# Les dépôts visés : celui du script, ou les Aria-* d'un dossier (un dépôt git chacun).
$depots = @()
if ($Dossier) {
    $depots = @(Get-ChildItem -LiteralPath $Dossier -Directory -Filter 'Aria-*' -Force |
            Where-Object { -not (Est-Lien $_) -and (Test-Path -LiteralPath (Join-Path $_.FullName '.git')) } |
            ForEach-Object { $_.FullName })
}
else {
    $depots = @(Split-Path -Parent $PSScriptRoot)
}

if ($ArbresDeTravail) {
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) { throw 'git est introuvable.' }
    # Les arbres d'où ce script est lancé : celui où il est rangé, et celui du dossier courant.
    $ici = @(foreach ($lieu in (Split-Path -Parent $PSScriptRoot), (Get-Location -PSProvider FileSystem).ProviderPath) {
            (Lancer-Git $lieu @('rev-parse', '--absolute-git-dir')).Lignes
        })
    $aRetirer = New-Object Collections.Generic.List[object]
    $lus = New-Object Collections.Generic.List[string]
    foreach ($depot in $depots) {
        $arbres = @(Lister-Arbre $depot)
        # Deux dossiers de -Dossier peuvent être deux arbres du même dépôt.
        if ($arbres.Count -eq 0 -or $lus -contains $arbres[0].Depot) { continue }
        $lus.Add($arbres[0].Depot)
        foreach ($arbre in $arbres) {
            $raison = Trouver-RaisonLocale $arbre
            if (-not $raison) { $raison = Trouver-RaisonDeFusion $arbre }
            if ($raison) { Write-Host "  gardé : $(Nommer-Arbre $arbre), $raison" }
            else { $aRetirer.Add($arbre) }
        }
    }
    Write-Host ''
    if ($aRetirer.Count -eq 0) {
        Write-Host 'Aucun arbre de travail à retirer.' -ForegroundColor Cyan
        exit 0
    }
    Write-Host 'À retirer :'
    $total = [long]0
    foreach ($arbre in $aRetirer) {
        $total += $arbre.Octets
        Write-Host ("  {0,10}  {1}, {2}" -f (Lisible $arbre.Octets), (Nommer-Arbre $arbre), $arbre.Preuve)
    }
    Write-Host ''
    Write-Host "Place gagnée : $(Lisible $total), pour $($aRetirer.Count) arbre(s) de travail. Leurs branches restent."
    if ($Montrer) {
        Write-Host 'Essai à blanc : rien n''a été retiré. Un arbre dont un programme se sert encore serait gardé.' -ForegroundColor Cyan
        exit 0
    }
    if (-not $SansDemander) {
        try { $reponse = "$(Read-Host 'Retirer ces arbres de travail ? (o/N)')".Trim() }
        catch { throw 'La question ne peut pas se poser ici : relance avec -SansDemander. Rien n''a été retiré.' }
        if ($reponse -notmatch '^[oO]') {
            Write-Host 'Rien n''a été retiré.'
            exit 0
        }
    }
    $echecs = 0
    $total = [long]0
    foreach ($arbre in $aRetirer) {
        $raison = Retirer-Arbre $arbre
        if ($raison) {
            $echecs++
            Write-Warning "Gardé : $(Nommer-Arbre $arbre), $raison"
        }
        else {
            $total += $arbre.Octets
            Write-Host "  retiré : $(Nommer-Arbre $arbre), tête $($arbre.Tete.Substring(0, 7))"
        }
    }
    Write-Host "Fait : $(Lisible $total) libérés." -ForegroundColor Cyan
    exit ([int]($echecs -gt 0))
}

$liste = @($depots | ForEach-Object { Lister-ASupprimer $_ })
if ($liste.Count -eq 0) {
    Write-Host 'Rien à nettoyer.' -ForegroundColor Cyan
    exit 0
}
$total = [long]0
foreach ($ligne in $liste) {
    $total += $ligne.Octets
    Write-Host ("  {0,10}  {1}" -f (Lisible $ligne.Octets), $ligne.Chemin)
}
Write-Host ''
Write-Host "Place gagnée : $(Lisible $total), dans $(@($liste | Select-Object -ExpandProperty Depot -Unique).Count) dépôt(s)."

if ($Montrer) {
    Write-Host 'Essai à blanc : rien n''a été supprimé.' -ForegroundColor Cyan
    exit 0
}
if (-not $SansDemander) {
    $reponse = (Read-Host 'Supprimer ces dossiers ? Ils se refont à la prochaine compilation. (o/N)').Trim()
    if ($reponse -notmatch '^[oO]') {
        Write-Host 'Rien n''a été supprimé.'
        exit 0
    }
}

$echecs = 0
foreach ($ligne in $liste) {
    try {
        Remove-Item -LiteralPath $ligne.Chemin -Recurse -Force
        Write-Host "  supprimé : $($ligne.Chemin)"
    }
    catch {
        # Un fichier verrouillé (une compilation en cours, l'exe lancé) : le reste continue.
        $echecs++
        Write-Warning "Pas supprimé : $($ligne.Chemin) ($($_.Exception.Message))"
    }
}
if ($echecs -gt 0) {
    Write-Warning "$echecs dossier(s) pas supprimé(s) : ferme ce qui s'en sert (compilation, exe lancé), puis relance."
    exit 1
}
Write-Host "Fait : $(Lisible $total) libérés." -ForegroundColor Cyan
