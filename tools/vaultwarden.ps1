<#
.SYNOPSIS
Prépare Vaultwarden à embarquer dans Aria-Vault.exe : sources vérifiées, compilation, interface web vérifiée,
archives et empreintes.

.DESCRIPTION
Lit tools\vaultwarden.json (version épinglée, commit, interface web et son SHA-256), puis écrit dans
.work\vaultwarden\ :

    vaultwarden.exe.gz                       Vaultwarden compilé, compressé : ce que l'exe embarque
    web-vault.tar.gz                         l'archive officielle de l'interface web, telle que publiée
    vaultwarden-<version>-sources.tar.gz     les sources exactes (AGPL-3.0), jointes à chaque release
    LICENCE-Vaultwarden-AGPL-3.0.txt         texte de la licence de Vaultwarden
    LICENCE-interface-web-GPL-3.0.txt        texte de la licence de l'interface web
    embarque.json                            versions, commit et empreintes de tout ce qui précède

Les sources sont prises au commit épinglé et vérifiées : le commit récupéré est celui de l'épingle, le tag officiel
y mène, et la version de l'interface web est celle que Vaultwarden y réclame. L'interface web n'est utilisée que si
son SHA-256 est celui de l'épingle et celui de sha256sums.txt, publié avec elle.

Compiler Vaultwarden demande git, Rust (rustup, qui lit le rust-toolchain.toml de Vaultwarden), tar.exe et OpenSSL
lié statiquement : OPENSSL_DIR doit désigner une installation « openssl:x64-windows-static » de vcpkg (la CI
l'installe). Le script n'écrit que sous .work\ du dépôt.

.PARAMETER Verifier
Contrôle seulement la forme de l'épingle : hors ligne, sans rien écrire. Les tests du dépôt le lancent.

.PARAMETER SansCompilation
Fait tout sauf compiler Vaultwarden : sources, interface web, archive des sources, licences. Pas d'exe ni de
vaultwarden.exe.gz. Pour essayer le reste de la chaîne sans OpenSSL ni attente.

.PARAMETER Sortie
Dossier de sortie, obligatoirement sous .work\ du dépôt. Défaut : .work\vaultwarden.

.EXAMPLE
.\tools\vaultwarden.ps1 -Verifier

.EXAMPLE
.\tools\vaultwarden.ps1 -SansCompilation -WhatIf
#>
#Requires -Version 5.1
[CmdletBinding(SupportsShouldProcess)]
param(
    [switch]$Verifier,
    [switch]$SansCompilation,
    [string]$Sortie = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$racine = Split-Path -Parent $PSScriptRoot
$depotVaultwarden = 'https://github.com/dani-garcia/vaultwarden'
$depotInterface = 'https://github.com/dani-garcia/bw_web_builds'

# Lance un programme natif et s'arrête s'il échoue. Sous Windows PowerShell 5.1, sa sortie d'erreur redirigée (git et
# cargo y écrivent leur progression) arrêterait le script : on lit son code de retour à la place.
function Lancer([string]$quoi, [scriptblock]$commande) {
    $ErrorActionPreference = 'Continue'
    & $commande
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw "$quoi a échoué (code $code)." }
}

# Comme Lancer, mais rend ce que le programme écrit sur sa sortie standard, une ligne par élément.
function Lire-Sortie([string]$quoi, [scriptblock]$commande) {
    $ErrorActionPreference = 'Continue'
    $lignes = @(& $commande 2>$null)
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw "$quoi a échoué (code $code)." }
    return $lignes
}

function Lire-Epingle {
    $chemin = Join-Path $PSScriptRoot 'vaultwarden.json'
    if (-not (Test-Path -LiteralPath $chemin -PathType Leaf)) { throw "$chemin est introuvable." }
    $texte = Get-Content -LiteralPath $chemin -Raw -Encoding UTF8
    try { $epingle = $texte | ConvertFrom-Json } catch { throw "tools\vaultwarden.json est illisible : $($_.Exception.Message)" }

    function Exiger([string]$quoi, [string]$valeur, [string]$motif) {
        if ($valeur -cnotmatch $motif) { throw "tools\vaultwarden.json : $quoi « $valeur » n'a pas la forme attendue ($motif)." }
    }
    foreach ($bloc in 'vaultwarden', 'webVault') {
        if (-not $epingle.PSObject.Properties[$bloc]) { throw "tools\vaultwarden.json : le bloc « $bloc » manque." }
    }
    $vw = $epingle.vaultwarden
    $web = $epingle.webVault
    # Seuls les dépôts officiels sont acceptés : une épingle ne peut pas envoyer le build ailleurs.
    if ($vw.depot -cne $depotVaultwarden) { throw "tools\vaultwarden.json : le dépôt de Vaultwarden doit être $depotVaultwarden." }
    if ($web.depot -cne $depotInterface) { throw "tools\vaultwarden.json : le dépôt de l'interface web doit être $depotInterface." }
    Exiger 'la version de Vaultwarden' $vw.version '\A\d+\.\d+\.\d+\z'
    Exiger 'le commit de Vaultwarden' $vw.commit '\A[0-9a-f]{40}\z'
    Exiger "la version de l'interface web" $web.version '\Av\d{4}\.\d+\.\d+\z'
    Exiger "le SHA-256 de l'interface web" $web.sha256 '\A[0-9a-f]{64}\z'
    if ($web.archive -cne "bw_web_$($web.version).tar.gz") {
        throw "tools\vaultwarden.json : l'archive de l'interface web doit s'appeler bw_web_$($web.version).tar.gz."
    }
    return $epingle
}

try { $epingle = Lire-Epingle }
catch {
    Write-Host "Échec : $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
$version = [string]$epingle.vaultwarden.version
$commit = [string]$epingle.vaultwarden.commit
$versionInterface = [string]$epingle.webVault.version

if ($Verifier) {
    Write-Host "Épingle valide : Vaultwarden $version ($($commit.Substring(0, 12))), interface web $versionInterface."
    exit 0
}

# ----- Garde-fous sur les dossiers : rien n'est écrit ni supprimé hors de .work\ du dépôt -----

$travail = Join-Path $racine '.work'
# Le défaut se calcule ici : $PSScriptRoot est vide dans la valeur par défaut d'un paramètre sous Windows PowerShell 5.1.
if (-not $Sortie) { $Sortie = Join-Path $travail 'vaultwarden' }
$sortieComplete = [IO.Path]::GetFullPath($Sortie)
$racineTravail = [IO.Path]::GetFullPath($travail).TrimEnd('\') + '\'
if (-not $sortieComplete.StartsWith($racineTravail, [StringComparison]::OrdinalIgnoreCase)) {
    throw "La sortie doit être sous $travail : $sortieComplete est refusé."
}
$sources = Join-Path $travail 'vaultwarden-src'
$cible = Join-Path $travail 'vaultwarden-cible'
$telechargement = Join-Path $travail 'vaultwarden-interface'
# Une jonction à la place de l'un de ces dossiers mènerait la suppression qui suit hors du dépôt.
foreach ($dossier in $travail, $sortieComplete, $sources, $telechargement) {
    if ((Test-Path -LiteralPath $dossier) -and ((Get-Item -LiteralPath $dossier -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "$dossier est un lien ou une jonction : rien n'est supprimé. Retire-le, puis relance."
    }
}

foreach ($outil in 'git', 'tar.exe') {
    if (-not (Get-Command $outil -ErrorAction SilentlyContinue)) { throw "$outil est introuvable." }
}
if (-not $SansCompilation) {
    foreach ($outil in 'cargo', 'rustc', 'rustup') {
        if (-not (Get-Command $outil -ErrorAction SilentlyContinue)) { throw "$outil est introuvable : installe Rust (rustup)." }
    }
    if (-not $env:OPENSSL_DIR) {
        throw ("OPENSSL_DIR n'est pas défini. Vaultwarden se lie à OpenSSL de façon statique : installe-le avec " +
            "« vcpkg install openssl:x64-windows-static » et pointe OPENSSL_DIR sur son dossier installed\x64-windows-static.")
    }
}

if (-not $PSCmdlet.ShouldProcess($sortieComplete, "Préparer Vaultwarden $version (sources, compilation, archives)")) { return }

foreach ($dossier in $sortieComplete, $sources, $telechargement) {
    if (Test-Path -LiteralPath $dossier) { Remove-Item -LiteralPath $dossier -Recurse -Force }
}
New-Item -ItemType Directory -Path $sortieComplete, $sources, $telechargement -Force | Out-Null

# ----- 1. Les sources, au commit épinglé -----

Write-Host "Sources de Vaultwarden $version, commit $($commit.Substring(0, 12))..."
Lancer 'git init' { git -C $sources init --quiet }
Lancer 'git remote add' { git -C $sources remote add origin $depotVaultwarden }
Lancer 'git fetch' { git -C $sources fetch --quiet --depth 1 origin $commit }
Lancer 'git checkout' { git -C $sources checkout --quiet --detach FETCH_HEAD }
$tete = (Lire-Sortie 'git rev-parse' { git -C $sources rev-parse HEAD } | Select-Object -First 1).Trim()
if ($tete -ne $commit) { throw "Le commit récupéré ($tete) n'est pas celui de l'épingle ($commit)." }

# Le tag officiel doit mener au commit épinglé (un tag annoté se lit avec ^{}).
$tag = "refs/tags/$version"
$referencesTag = @(Lire-Sortie 'git ls-remote' { git ls-remote $depotVaultwarden $tag "$tag^{}" })
$pointe = ''
foreach ($ligne in $referencesTag) {
    $morceaux = "$ligne" -split '\s+'
    if ($morceaux.Count -ge 2 -and $morceaux[1] -ceq "$tag^{}") { $pointe = $morceaux[0] }
}
if (-not $pointe) {
    foreach ($ligne in $referencesTag) {
        $morceaux = "$ligne" -split '\s+'
        if ($morceaux.Count -ge 2 -and $morceaux[1] -ceq $tag) { $pointe = $morceaux[0] }
    }
}
if ($pointe -ne $commit) { throw "Le tag officiel $version pointe sur « $pointe », pas sur le commit de l'épingle ($commit)." }

# La version de l'interface web que Vaultwarden réclame doit être celle de l'épingle.
$reglagesDocker = Get-Content -LiteralPath (Join-Path $sources 'docker\DockerSettings.yaml') -Raw -Encoding UTF8
if (-not ($reglagesDocker -match '(?m)^vault_version:\s*"?([^"\s]+)')) { throw "vault_version est introuvable dans docker\DockerSettings.yaml." }
if ($Matches[1] -ne $versionInterface) {
    throw "Vaultwarden $version réclame l'interface web $($Matches[1]), mais l'épingle donne $versionInterface."
}

# ----- 2. La compilation -----

$empreinteExe = $null
$empreinteGz = $null
$versionRust = 'non compilé'
if (-not $SansCompilation) {
    Write-Host "Compilation de Vaultwarden (longue : plusieurs minutes, 20 à 40 sur un runner)..."
    $anciennes = @{}
    foreach ($nom in 'OPENSSL_STATIC', 'RUSTFLAGS', 'CARGO_TARGET_DIR') { $anciennes[$nom] = [Environment]::GetEnvironmentVariable($nom) }
    $env:OPENSSL_STATIC = '1'
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    $env:CARGO_TARGET_DIR = $cible
    Push-Location -LiteralPath $sources
    try {
        # Sans argument, rustup installe la toolchain du rust-toolchain.toml de Vaultwarden, au commit épinglé.
        Lancer 'rustup toolchain install' { rustup toolchain install }
        Lancer 'cargo build' { cargo build --features sqlite --release --locked --target x86_64-pc-windows-msvc }
        $versionRust = (Lire-Sortie 'rustc --version' { rustc --version } | Select-Object -First 1).Trim()
    }
    finally {
        Pop-Location
        foreach ($nom in $anciennes.Keys) { [Environment]::SetEnvironmentVariable($nom, $anciennes[$nom]) }
    }
    $compile = Join-Path $cible 'x86_64-pc-windows-msvc\release\vaultwarden.exe'
    if (-not (Test-Path -LiteralPath $compile -PathType Leaf)) { throw "vaultwarden.exe est absent de $cible après la compilation." }
    $empreinteExe = (Get-FileHash -LiteralPath $compile -Algorithm SHA256).Hash.ToLowerInvariant()

    # vaultwarden.exe -> vaultwarden.exe.gz
    $gz = Join-Path $sortieComplete 'vaultwarden.exe.gz'
    $entree = [IO.File]::OpenRead($compile)
    try {
        $fichier = [IO.File]::Create($gz)
        try {
            $flux = New-Object IO.Compression.GZipStream($fichier, [IO.Compression.CompressionLevel]::Optimal)
            try { $entree.CopyTo($flux) } finally { $flux.Dispose() }
        }
        finally { $fichier.Dispose() }
    }
    finally { $entree.Dispose() }
    $empreinteGz = (Get-FileHash -LiteralPath $gz -Algorithm SHA256).Hash.ToLowerInvariant()
}

# ----- 3. L'interface web, vérifiée -----

Write-Host "Interface web $versionInterface..."
$archive = [string]$epingle.webVault.archive
$base = "$depotInterface/releases/download/$versionInterface"
$archiveLocale = Join-Path $telechargement $archive
$sommesLocales = Join-Path $telechargement 'sha256sums.txt'
$ProgressPreference = 'SilentlyContinue'
Invoke-WebRequest -Uri "$base/$archive" -OutFile $archiveLocale -UseBasicParsing -TimeoutSec 600
Invoke-WebRequest -Uri "$base/sha256sums.txt" -OutFile $sommesLocales -UseBasicParsing -TimeoutSec 120
$attenduEpingle = [string]$epingle.webVault.sha256
$attenduRelease = ''
foreach ($ligne in (Get-Content -LiteralPath $sommesLocales -Encoding UTF8)) {
    if ("$ligne" -match ('\A([0-9a-fA-F]{64})\s+' + [regex]::Escape($archive) + '\s*\z')) { $attenduRelease = $Matches[1].ToLowerInvariant() }
}
$obtenu = (Get-FileHash -LiteralPath $archiveLocale -Algorithm SHA256).Hash.ToLowerInvariant()
if ($attenduRelease -ne $attenduEpingle) { throw "sha256sums.txt ($attenduRelease) ne donne pas le SHA-256 de l'épingle ($attenduEpingle) pour $archive." }
if ($obtenu -ne $attenduEpingle) { throw "L'interface web téléchargée a le SHA-256 $obtenu, pas celui de l'épingle ($attenduEpingle) : rien n'est utilisé." }

# Le contenu doit avoir la forme attendue : un dossier web-vault avec son index.html.
$liste = @(Lire-Sortie 'tar -tzf' { tar.exe -tzf $archiveLocale })
if (-not ($liste -contains 'web-vault/index.html')) { throw "$archive ne contient pas web-vault/index.html." }
Copy-Item -LiteralPath $archiveLocale -Destination (Join-Path $sortieComplete 'web-vault.tar.gz')

# ----- 4. Les sources exactes (AGPL-3.0) et les licences -----

$nomSources = "vaultwarden-$version-sources.tar.gz"
$archiveSources = Join-Path $sortieComplete $nomSources
# git archive prend l'arbre du commit, pas le dossier de travail : rien de la compilation n'y entre.
Lancer 'git archive' { git -C $sources archive --format=tar.gz "--prefix=vaultwarden-$version/" -o $archiveSources $commit }
$empreinteSources = (Get-FileHash -LiteralPath $archiveSources -Algorithm SHA256).Hash.ToLowerInvariant()

$licenceVaultwarden = Join-Path $sources 'LICENSE.txt'
if (-not (Test-Path -LiteralPath $licenceVaultwarden -PathType Leaf)) { throw "LICENSE.txt est absent des sources de Vaultwarden." }
Copy-Item -LiteralPath $licenceVaultwarden -Destination (Join-Path $sortieComplete 'LICENCE-Vaultwarden-AGPL-3.0.txt')
# Texte officiel de la GPL-3.0, gardé dans le dépôt : gnu.org ne répond pas toujours aux runners.
$licenceInterface = Join-Path $racine 'licences\GPL-3.0.txt'
if (-not (Test-Path -LiteralPath $licenceInterface -PathType Leaf)) { throw "licences\GPL-3.0.txt est absent du dépôt." }
Copy-Item -LiteralPath $licenceInterface -Destination (Join-Path $sortieComplete 'LICENCE-interface-web-GPL-3.0.txt')

# ----- 5. Le relevé de ce qui a été préparé -----

$releve = [ordered]@{
    vaultwarden = [ordered]@{
        version = $version; commit = $commit; compile = (-not $SansCompilation)
        sha256Exe = $empreinteExe; sha256Gz = $empreinteGz; rust = $versionRust
    }
    interfaceWeb = [ordered]@{ version = $versionInterface; archive = $archive; sha256 = $obtenu }
    sources = [ordered]@{ nom = $nomSources; sha256 = $empreinteSources }
}
$json = $releve | ConvertTo-Json -Depth 5
[IO.File]::WriteAllText((Join-Path $sortieComplete 'embarque.json'), $json, (New-Object Text.UTF8Encoding($false)))

Write-Host "Prêt : $sortieComplete"
Get-ChildItem -LiteralPath $sortieComplete | ForEach-Object { Write-Host ("  {0,-45} {1,10:N1} Mo" -f $_.Name, ($_.Length / 1MB)) }
$releve
