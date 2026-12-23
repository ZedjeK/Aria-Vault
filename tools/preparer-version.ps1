<#
.SYNOPSIS
Prépare les fichiers d'une version : numéro, verrous, licences, notes et journal, en une commande.

.DESCRIPTION
Fichier du socle commun : le même dans toutes les applis et dans le dépôt modèle.

Dans une appli : le numéro dans [workspace.package] de Cargo.toml (là où tools\version.ps1 le lit), les crates de
l'appli dans Cargo.lock, LICENCES-TIERS.txt (crates par tools\licences-rust.ps1, versions de l'interface et de Rust par
tools\licences-versions.ps1), docs\releases\vX.Y.Z.md tiré de .github\release-notes.md avec les lignes « Non publié »
du CHANGELOG, et le bloc « Non publié » qui devient la version.
Puis verifier-release.ps1 liste ce qui reste à faire. Les notes gardent le commentaire du modèle : la version reste
refusée tant que tu ne les as pas relues et ce commentaire supprimé. Une appli qui génère ses licences avec un autre
outil n'a pas licences-rust.ps1 : le script le dit, et c'est à toi de lancer cet outil avant de committer.

Dans le dépôt modèle : les deux versions du socle, leurs verrous (squelette compris) et la section de
docs\MODELE-JOURNAL.md, avec une ligne par PR depuis le dernier tag et des « [à compléter] » à remplir : publier.ps1
refuse le tag tant qu'il en reste un.

Une version d'essai (X.Y.Z-essai.N) ne touche pas au CHANGELOG. La version actuelle d'une appli se prépare aussi, tant
qu'elle n'a pas ses notes : c'est la première release d'une appli neuve.

Rien n'est commité ni poussé. Le dépôt doit être propre au départ : « git restore . » puis « git clean -n » annulent.

    .\tools\preparer-version.ps1 -Version 1.4.0 -Montrer    la liste de ce qui changerait, sans rien écrire
    .\tools\preparer-version.ps1 -Version 1.4.0
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    # La version à préparer, sans le « v » : X.Y.Z, ou X.Y.Z-essai.N pour une version d'essai.
    [Parameter(Mandatory)]
    [ValidatePattern('\A\d+\.\d+\.\d+(-essai\.[1-9]\d*)?\z')]
    [string]$Version,

    # Essai à blanc : les fichiers qui changeraient, sans rien écrire.
    [switch]$Montrer
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$racine = Split-Path -Parent $PSScriptRoot
$tag = "v$Version"
$essai = $Version -match '-essai\.'
# Les fichiers à écrire, tous calculés avant la première écriture : une erreur ne laisse rien à moitié fait.
$aEcrire = [ordered]@{}

# Sous Windows PowerShell 5.1, une sortie d'erreur redirigée arrêterait le script : on lit le code de retour.
function Lancer-Git([string[]]$arguments) {
    $ErrorActionPreference = 'Continue'
    # git écrit en UTF-8 ; sans ceci, les accents des sujets seraient lus dans la page de code de la console.
    $avant = [Console]::OutputEncoding
    try {
        [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
        $sortie = @(& git -C $racine -c core.quotepath=off $arguments 2>$null)
        $code = $LASTEXITCODE
    }
    finally { [Console]::OutputEncoding = $avant }
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { return $null }
    return , $sortie
}

function Lire([string]$relatif) {
    $chemin = Join-Path $racine $relatif
    if (-not (Test-Path -LiteralPath $chemin -PathType Leaf)) { return $null }
    return [IO.File]::ReadAllText($chemin, [Text.Encoding]::UTF8)
}

# Réécrit un fichier en gardant sa marque d'ordre des octets (BOM) s'il en avait une.
function Ecrire([string]$relatif, [string]$texte) {
    $chemin = Join-Path $racine $relatif
    $bom = $false
    if (Test-Path -LiteralPath $chemin -PathType Leaf) {
        $octets = [IO.File]::ReadAllBytes($chemin)
        $bom = $octets.Length -ge 3 -and $octets[0] -eq 0xEF -and $octets[1] -eq 0xBB -and $octets[2] -eq 0xBF
    }
    else { $null = New-Item -ItemType Directory -Path (Split-Path -Parent $chemin) -Force }
    [IO.File]::WriteAllText($chemin, $texte, (New-Object Text.UTF8Encoding $bom))
}

# Remplace le groupe « numero » de chaque occurrence du motif ; une erreur si le fichier n'en a pas le bon compte.
function Remplacer-Numero([string]$relatif, [string]$motif, [int]$attendues) {
    $texte = if ($aEcrire.Contains($relatif)) { $aEcrire[$relatif] } else { Lire $relatif }
    if ($null -eq $texte) { throw "$relatif est introuvable." }
    $trouvees = [regex]::Matches($texte, $motif)
    if ($trouvees.Count -ne $attendues) {
        throw "$relatif : $($trouvees.Count) numéro(s) de version trouvé(s), $attendues attendu(s). Rien n'est écrit."
    }
    for ($i = $trouvees.Count - 1; $i -ge 0; $i--) {
        $groupe = $trouvees[$i].Groups['numero']
        $texte = $texte.Remove($groupe.Index, $groupe.Length).Insert($groupe.Index, $Version)
    }
    $aEcrire[$relatif] = $texte
}

function Verifier-Ordre([string]$ancienne) {
    if ($ancienne -ceq $Version) { throw "Le dépôt est déjà en version $Version." }
    if ([version]($Version -replace '-.*') -lt [version]($ancienne -replace '-.*')) {
        throw "$Version est plus ancienne que la version du dépôt ($ancienne)."
    }
}

function Preparer-Modele {
    $crate = 'socle\coeur\Cargo.toml'
    $trouve = [regex]::Match((Lire $crate), '(?m)^version\s*=\s*"([^"]+)"')
    if (-not $trouve.Success) { throw "Version introuvable dans $crate." }
    Verifier-Ordre $trouve.Groups[1].Value

    Remplacer-Numero $crate '(?m)^version\s*=\s*"(?<numero>[^"]+)"' 1
    foreach ($verrou in 'socle\coeur\Cargo.lock', 'stacks\rust-tauri\Cargo.lock') {
        Remplacer-Numero $verrou 'name = "aria-coeur"\r?\nversion = "(?<numero>[^"]+)"' 1
    }
    Remplacer-Numero 'socle\interface\package.json' '(?m)^  "version": "(?<numero>[^"]+)"' 1
    Remplacer-Numero 'socle\interface\package-lock.json' '"name": "aria-interface",\s+"version": "(?<numero>[^"]+)"' 2
    Remplacer-Numero 'stacks\rust-tauri\interface\package-lock.json' '"node_modules/aria-interface": \{\s+"version": "(?<numero>[^"]+)"' 1

    $relatif = 'docs\MODELE-JOURNAL.md'
    $journal = Lire $relatif
    if ($journal -match "(?m)^## $([regex]::Escape($tag))\s*$") { return }
    $premiere = [regex]::Match($journal, '(?m)^## v')
    if (-not $premiere.Success) { throw "$relatif n'a aucune section « ## vX.Y.Z »." }
    $dernier = Lancer-Git @('describe', '--tags', '--abbrev=0', '--match', 'v*')
    $plage = if ($dernier) { "$($dernier[0])..HEAD" } else { 'HEAD' }
    $sujets = Lancer-Git @('log', $plage, '--first-parent', '--reverse', '--format=%s')
    $lignes = @(foreach ($sujet in @($sujets)) {
            $pr = [regex]::Match("$sujet", '\A(.*?)\s*\(#(\d+)\)\z')
            if ($pr.Success) { "| #$($pr.Groups[2].Value) | $($pr.Groups[1].Value.Replace('|', '\|')) |" }
        })
    if ($lignes.Count -eq 0) { $lignes = @('| [à compléter] | [à compléter] |') }
    $fin = if ($journal.Contains("`r`n")) { "`r`n" } else { "`n" }
    $section = @("## $tag", '', '[à compléter : ce que la version apporte, et si « Monter le socle » suffit]', '',
        '### Ce qui change', '', '| PR | Sujet |', '| --- | --- |') + $lignes + @('', '### À reporter dans les applis', '',
        '**Socle commun** : la PR « Monter le socle » les reprend (décision 0021). Une appli dont le workflow de montée est plus ancien reprend à la main ceux que `.\tools\verifier-socle.ps1` signale en retard.', '',
        '[à compléter : les autres gestes, ou supprime cette ligne]', '', '')
    $aEcrire[$relatif] = $journal.Insert($premiere.Index, ($section -join $fin))
}

function Preparer-Appli {
    $cargo = Lire 'Cargo.toml'
    # [^\[] : le numéro doit être dans [workspace.package], avant la section suivante.
    $motif = '(?m)^\[workspace\.package\]\s*$(?:\r?\n(?!\s*\[).*)*?\r?\n\s*version\s*=\s*"(?<numero>[^"]*)"'
    $trouve = if ($null -ne $cargo) { [regex]::Match($cargo, $motif) } else { $null }
    if ($null -eq $trouve -or -not $trouve.Success) { throw 'Version introuvable dans [workspace.package] de Cargo.toml.' }
    $ancienne = $trouve.Groups['numero'].Value
    $relatifNotes = "docs\releases\$tag.md"
    $notesPretes = $null -ne (Lire $relatifNotes)
    # Une appli neuve porte déjà le numéro de sa première release : il se prépare tel quel, tant qu'il n'a pas ses notes.
    if ($ancienne -cne $Version) { Verifier-Ordre $ancienne }
    elseif ($notesPretes) { throw "Le dépôt est déjà en version $Version, et $relatifNotes existe : donne la version suivante." }
    Remplacer-Numero 'Cargo.toml' $motif 1

    $verrou = Lire 'Cargo.lock'
    if ($null -ne $verrou) {
        # Les crates de l'appli : sans « source » (ni crates.io ni git) et à l'ancienne version.
        $blocs = [regex]::Split($verrou, '(?m)^(?=\[\[package\]\])')
        for ($i = 0; $i -lt $blocs.Count; $i++) {
            if ($blocs[$i] -notmatch '(?m)^source = ') {
                $blocs[$i] = $blocs[$i] -replace "(?m)^version = `"$([regex]::Escape($ancienne))`"", "version = `"$Version`""
            }
        }
        $aEcrire['Cargo.lock'] = -join $blocs
    }

    $changelog = Lire 'CHANGELOG.md'
    $nouveautes = @()
    if ($null -ne $changelog) {
        $bloc = [regex]::Match($changelog, '(?ms)^## Non publié[ \t]*\r?\n(.*?)(?=^## |\z)')
        if ($bloc.Success) {
            $nouveautes = @($bloc.Groups[1].Value -split '\r?\n' | Where-Object { $_ -match '^(- |\s{2,}\S)' })
        }
        if (-not $essai) {
            if (-not $bloc.Success) { throw 'CHANGELOG.md n''a pas de bloc « ## Non publié ».' }
            if ($nouveautes.Count -eq 0) { throw 'Le bloc « Non publié » du CHANGELOG est vide : rien à sortir.' }
            $fin = if ($changelog.Contains("`r`n")) { "`r`n" } else { "`n" }
            $titre = [regex]::Match($changelog, '(?m)^## Non publié')
            $aEcrire['CHANGELOG.md'] = $changelog.Remove($titre.Index, $titre.Length).Insert($titre.Index, "## Non publié$fin$fin## $Version")
        }
    }

    if ($notesPretes) {
        Write-Warning "$relatifNotes existe déjà : gardé tel quel."
        return
    }
    $modele = Lire '.github\release-notes.md'
    if ($null -eq $modele) { throw '.github\release-notes.md est introuvable.' }
    $notes = $modele.Replace('{VERSION}', $Version)
    $origine = Lancer-Git @('remote', 'get-url', 'origin')
    if ($origine -and "$($origine[0])" -match 'github\.com[:/]([^/]+/[^/]+?)(\.git)?/?\z') {
        $notes = $notes.Replace('{REPO_URL}', "https://github.com/$($Matches[1])")
    }
    $section = [regex]::Match($notes, '(?ms)^## Nouveautés[ \t]*\r?\n(.*?)(?=^## |\z)')
    if ($section.Success -and $nouveautes.Count -gt 0) {
        $fin = if ($notes.Contains("`r`n")) { "`r`n" } else { "`n" }
        $contenu = $section.Groups[1]
        $notes = $notes.Remove($contenu.Index, $contenu.Length).Insert($contenu.Index, "$fin$($nouveautes -join $fin)$fin$fin")
    }
    $aEcrire[$relatifNotes] = $notes
}

$modifs = Lancer-Git @('status', '--porcelain')
if ($null -eq $modifs) { throw "$racine n'est pas un dépôt git." }
if (-not $Montrer -and $modifs.Count -gt 0) {
    throw 'Des modifications sont en cours : valide-les ou mets-les de côté, pour que la préparation reste annulable.'
}

$dansLeModele = Test-Path -LiteralPath (Join-Path $racine 'socle\coeur\Cargo.toml') -PathType Leaf
if ($dansLeModele) { Preparer-Modele } else { Preparer-Appli }
# Un numéro préparé tel quel laisse Cargo.toml et Cargo.lock comme ils sont.
foreach ($relatif in @($aEcrire.Keys)) { if ($aEcrire[$relatif] -ceq (Lire $relatif)) { $aEcrire.Remove($relatif) } }

Write-Host "Version $Version, fichiers $(if ($Montrer) { 'qui changeraient' } else { 'préparés' }) :"
foreach ($relatif in $aEcrire.Keys) { Write-Host "  $relatif" }
$versionsCitees = Join-Path $PSScriptRoot 'licences-versions.ps1'
$perimees = @(if (-not $dansLeModele -and (Test-Path -LiteralPath $versionsCitees -PathType Leaf)) { & $versionsCitees })
foreach ($perimee in $perimees) {
    Write-Host "  LICENCES-TIERS.txt ($($perimee.Nom) $($perimee.Citee) devient $($perimee.Embarquee))"
}
$licences = Join-Path $PSScriptRoot 'licences-rust.ps1'
$avecVerrou = -not $dansLeModele -and (Test-Path -LiteralPath (Join-Path $racine 'Cargo.lock'))
$avecLicences = $avecVerrou -and (Test-Path -LiteralPath $licences)
if ($avecLicences) { Write-Host '  LICENCES-TIERS.txt (tools\licences-rust.ps1)' }
elseif ($avecVerrou) {
    Write-Warning ('LICENCES-TIERS.txt n''est pas régénéré : ce dépôt n''a pas tools\licences-rust.ps1. ' +
        'Lance sa propre commande de licences avant de committer.')
}
if ($Montrer) {
    Write-Host 'Essai à blanc : rien n''est écrit.'
    exit 0
}

foreach ($relatif in $aEcrire.Keys) { Ecrire $relatif $aEcrire[$relatif] }
if ($perimees.Count -gt 0) { $null = & $versionsCitees -Corriger }

if ($avecLicences) {
    try { & $licences }
    catch { Write-Warning "LICENCES-TIERS.txt n'est pas régénéré : $($_.Exception.Message) Relance .\tools\licences-rust.ps1." }
}

Write-Host ''
if ($dansLeModele) {
    Write-Host "Reste à faire : remplir les « [à compléter] » de docs\MODELE-JOURNAL.md, puis la PR de version."
}
else {
    & (Join-Path $PSScriptRoot 'verifier-release.ps1') -Tag $tag -EssaiABlanc
    Write-Host 'Reste à faire : relire les notes, puis la PR de version.'
}
exit 0
