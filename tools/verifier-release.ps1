<#
.SYNOPSIS
Vérifie qu'une version est prête à sortir : notes de version complètes, fiche projet et licences sans trou.

.DESCRIPTION
Lancé par release.yml avant le build. Commun à toutes les stacks.

    .\tools\verifier-release.ps1 -Tag v1.2.3      liste tous les trous, puis échoue s'il y en a
    .\tools\verifier-release.ps1 -Tag v1.2.3-essai.1   pareil pour une version d'essai (préversion, décision 0014)
    .\tools\verifier-release.ps1 -EssaiABlanc     liste les trous sans échouer ; le tag vient de tools\version.ps1

Contrôles :
  - docs\releases\<tag>.md existe ;
  - il ne garde ni {VERSION}, ni {REPO_URL}, ni marqueur du modèle, ni commentaire HTML du modèle ;
  - il dit de décompresser le zip avant de lancer l'exe ;
  - LICENCES-TIERS.txt ne garde ni « à renseigner » ni « à compléter » ;
  - avec un Cargo.lock, LICENCES-TIERS.txt porte son empreinte (liste des crates Rust à jour), sur une ligne
    « Cargo.lock (SHA-256, fins de ligne LF) : <empreinte> », quel que soit l'outil qui génère la liste ;
  - les versions que LICENCES-TIERS.txt cite pour l'interface et pour Rust sont celles que l'appli embarque
    (tools\licences-versions.ps1) ;
  - aucune ligne du tableau de docs\FICHE.md ne garde « à renseigner ».

À regarder, sans bloquer la version (la vitrine du dépôt) :
  - le README garde « À partir de la version qui suivra… », a des lignes de plus de 120 caractères, ou ne suit plus
    les sections du squelette ;
  - docs\capture.png manque ; ou la version ajoute ou modifie quelque chose (CHANGELOG) : relire « Ce qu'il fait » et
    la capture, plus ancienne que la version précédente quand l'historique git le dit.
#>
[CmdletBinding()]
param(
    [string]$Tag,
    [switch]$EssaiABlanc
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$racine = Split-Path -Parent $PSScriptRoot

if (-not $Tag) {
    $version = "$(& (Join-Path $PSScriptRoot 'version.ps1') | Select-Object -Last 1)".Trim()
    $Tag = "v$version"
}
if ($Tag -notmatch '\Av\d+\.\d+\.\d+(-essai\.[1-9]\d*)?\z') {
    throw "Tag inattendu : « $Tag ». Attendu : vX.Y.Z, ou vX.Y.Z-essai.N pour une version d'essai."
}

$problemes = New-Object Collections.Generic.List[string]

function Lire([string]$relatif) {
    $chemin = Join-Path $racine $relatif
    if (-not (Test-Path -LiteralPath $chemin -PathType Leaf)) { return $null }
    return [IO.File]::ReadAllText($chemin, [Text.Encoding]::UTF8)
}

# Notes de version
$relatifNotes = "docs\releases\$Tag.md"
$notes = Lire $relatifNotes
if ($null -eq $notes) {
    $problemes.Add("$relatifNotes n'existe pas : pars de .github\release-notes.md.")
}
else {
    if ($notes -match '\{VERSION\}|\{REPO_URL\}') { $problemes.Add("$relatifNotes garde {VERSION} ou {REPO_URL}.") }
    # Motif écrit « <<STACK\: » : écrit en clair, il serait pris pour un marqueur oublié dans ce fichier même.
    if ($notes -match '\{\{|<<STACK\:') { $problemes.Add("$relatifNotes garde un marqueur du modèle.") }
    if ($notes.Contains('<!--')) { $problemes.Add("$relatifNotes garde un commentaire HTML : celui du modèle est à supprimer.") }
    # Les mots d'une mention peuvent être coupés par une fin de ligne, ici comme dans les contrôles qui suivent.
    if ($notes -notmatch "(?i)d[ée]compresse\s+d['’]abord") {
        $problemes.Add("$relatifNotes ne dit pas « décompresse d'abord le zip » : c'est obligatoire dans chaque version.")
    }
}

# Licences des composants embarqués
$licences = Lire 'LICENCES-TIERS.txt'
if ($null -eq $licences) { $problemes.Add("LICENCES-TIERS.txt n'existe pas.") }
elseif ($licences -match '(?i)à\s+(renseigner|compléter)') {
    $problemes.Add("LICENCES-TIERS.txt garde « à renseigner » ou « à compléter ».")
}

# Avec un Cargo.lock, la liste des crates Rust (générée par tools\licences-rust.ps1, ou par l'outil de l'appli) doit
# porter son empreinte : une liste générée avant la dernière mise à jour des dépendances ne correspond plus à ce que
# l'exe embarque.
$verrou = Join-Path $racine 'Cargo.lock'
if ($null -ne $licences -and (Test-Path -LiteralPath $verrou -PathType Leaf)) {
    # Fins de ligne ramenées à LF : la même empreinte sous Windows et sous Linux.
    $texteVerrou = [IO.File]::ReadAllText($verrou, [Text.Encoding]::UTF8).Replace("`r`n", "`n")
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $empreinte = -join ($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($texteVerrou)) | ForEach-Object { $_.ToString('x2') }) }
    finally { $sha.Dispose() }
    $ecrite = [regex]::Match($licences, 'Cargo\.lock \(SHA-256, fins de ligne LF\) : ([0-9a-f]{64})')
    # Le script de la stack n'est nommé que s'il est là : une appli peut générer sa liste avec un autre outil.
    $commande = 'la commande de licences de ce dépôt'
    if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'licences-rust.ps1') -PathType Leaf) { $commande = '.\tools\licences-rust.ps1' }
    if (-not $ecrite.Success) {
        $problemes.Add("LICENCES-TIERS.txt n'a pas la liste des crates Rust : lance $commande.")
    }
    elseif ($ecrite.Groups[1].Value -ne $empreinte) {
        $problemes.Add("LICENCES-TIERS.txt ne correspond plus à Cargo.lock : relance $commande.")
    }
}

# Les versions citées pour l'interface et pour Rust : une montée de dépendance ne touche pas ce fichier.
$versionsCitees = Join-Path $PSScriptRoot 'licences-versions.ps1'
if ($null -ne $licences -and (Test-Path -LiteralPath $versionsCitees -PathType Leaf)) {
    foreach ($perimee in @(& $versionsCitees)) {
        $problemes.Add("LICENCES-TIERS.txt cite $($perimee.Nom) $($perimee.Citee), l'appli embarque la $($perimee.Embarquee) : " +
            'lance .\tools\licences-versions.ps1 -Corriger.')
    }
}

# Fiche projet : seules les lignes du tableau comptent, la phrase sous le tableau cite « à renseigner » exprès.
$fiche = Lire 'docs\FICHE.md'
if ($null -eq $fiche) { $problemes.Add("docs\FICHE.md n'existe pas.") }
else {
    $trous = @($fiche -split "`r?`n" | Where-Object { $_ -match '^\|' -and $_ -match '(?i)à renseigner' } |
        ForEach-Object { ($_ -split '\|')[1].Trim() })
    if ($trous.Count -gt 0) { $problemes.Add("docs\FICHE.md garde « à renseigner » : $($trous -join ', ').") }
}

# ----- Vitrine : à regarder, sans bloquer la version -----

$avertissements = New-Object Collections.Generic.List[string]

# Les titres du squelette du README, dans l'ordre ; les deux facultatifs peuvent manquer.
$titresDuSquelette = @("Ce qu'il fait", 'Avant de commencer', 'Installation', 'Si ça ne marche pas', 'Premiers pas',
    'Au quotidien', 'Où sont tes données', 'Désinstaller', 'Mises à jour', 'Sécurité', 'Limites à connaître',
    'Provenance des composants', 'Compiler soi-même', 'Structure', 'Licence')
$titresFacultatifs = @('Au quotidien', 'Provenance des composants')

$readme = Lire 'README.md'
if ($null -ne $readme) {
    $lignesReadme = @($readme -split "`r?`n")
    # Une mention « à partir de la version qui suivra » décrit ce que cette version fait sortir (contrat, principe 4).
    if ($readme -match "(?i)à\s+partir\s+de\s+la\s+version\s+qui\s+suivra") {
        $avertissements.Add("README.md garde « À partir de la version qui suivra… » : réécris ces passages au présent, cette version les fait sortir.")
    }
    # Lignes de plus de 120 caractères, hors blocs de code et hors lignes qui portent une adresse.
    $longues = New-Object Collections.Generic.List[int]
    $dansCode = $false
    for ($i = 0; $i -lt $lignesReadme.Count; $i++) {
        $ligne = $lignesReadme[$i]
        if ($ligne -match '^\s*```') { $dansCode = -not $dansCode; continue }
        if (-not $dansCode -and $ligne.Length -gt 120 -and $ligne -notmatch '://') { $longues.Add($i + 1) }
    }
    if ($longues.Count -gt 0) {
        $avertissements.Add("README.md a $($longues.Count) ligne(s) de plus de 120 caractères (ligne(s) $((@($longues) | Select-Object -First 5) -join ', ')).")
    }
    # Les titres du squelette : présents, et dans son ordre.
    $titres = @($lignesReadme | Where-Object { $_ -match '^## ' } | ForEach-Object { $_.Substring(3).Trim() })
    $manquants = @($titresDuSquelette | Where-Object { $titresFacultatifs -notcontains $_ -and $titres -notcontains $_ })
    if ($manquants.Count -gt 0) { $avertissements.Add("README.md n'a pas les sections du squelette : $($manquants -join ', ').") }
    $presents = @($titres | Where-Object { $titresDuSquelette -contains $_ })
    $attendus = @($titresDuSquelette | Where-Object { $presents -contains $_ })
    if (($presents -join '|') -ne ($attendus -join '|')) {
        $avertissements.Add("README.md ne suit plus l'ordre des sections du squelette : $($attendus -join ', ').")
    }
}

# La capture du README et « Ce qu'il fait », quand la version ajoute ou change quelque chose.
$capture = Join-Path $racine 'docs\capture.png'
$changelog = Lire 'CHANGELOG.md'
$section = ''
if ($null -ne $changelog) {
    # La section de la version, « Non publié » seulement à défaut : preparer-version.ps1 en laisse un vide au-dessus d'elle.
    foreach ($titre in "(?<![\d.])$([regex]::Escape($Tag.Substring(1)))(?![\d.-])", 'Non publié') {
        $trouvee = [regex]::Match($changelog, "(?ms)^## [^\r\n]*$titre[^\r\n]*\r?\n(.*?)(?=^## |\z)")
        if ($trouvee.Success) { $section = $trouvee.Groups[1].Value; break }
    }
}
$changeLEcran = $section -match '(?m)^### (Ajouté|Modifié)'
if (-not (Test-Path -LiteralPath $capture -PathType Leaf)) {
    $avertissements.Add("docs\capture.png manque : le README n'a pas de capture (fiche, « Capture du README »).")
}
elseif ($changeLEcran) {
    $avertissements.Add("Le CHANGELOG de cette version ajoute ou modifie quelque chose : relis « Ce qu'il fait » et la capture du README.")
    # Avec l'historique git : une capture plus ancienne que la version précédente est sans doute dépassée.
    $ErrorActionPreference = 'Continue'
    $precedente = "$(git -C $racine describe --tags --abbrev=0 --match 'v*' --exclude $Tag HEAD 2>$null)".Trim()
    $dateCapture = "$(git -C $racine log -1 --format=%ct -- docs/capture.png 2>$null)".Trim()
    $datePrecedente = if ($precedente) { "$(git -C $racine log -1 --format=%ct $precedente 2>$null)".Trim() } else { '' }
    $ErrorActionPreference = 'Stop'
    if ($dateCapture -match '^\d+$' -and $datePrecedente -match '^\d+$' -and [long]$dateCapture -lt [long]$datePrecedente) {
        $avertissements.Add("docs\capture.png date d'avant $precedente : refais-la si l'écran a changé.")
    }
}

foreach ($a in $avertissements) { Write-Host "  à regarder : $a" -ForegroundColor Yellow }

if ($problemes.Count -eq 0) {
    Write-Host "Version $Tag prête : notes, fiche projet et licences complètes."
    exit 0
}
foreach ($p in $problemes) { Write-Host "  - $p" }
if ($EssaiABlanc) {
    Write-Host "Essai à blanc : $($problemes.Count) point(s) à régler avant de pousser le tag $Tag."
    exit 0
}
Write-Host "Version $Tag pas prête : $($problemes.Count) point(s) à régler. Aucune release." -ForegroundColor Red
exit 1
