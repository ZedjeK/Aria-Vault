<#
.SYNOPSIS
Compile Aria Vault en un exe portable, dans .work\sortie\.

.DESCRIPTION
Compile l'interface (Svelte, dans interface\dist), puis l'exe Rust qui l'embarque : Aria-Vault.exe, un seul
fichier, rien à extraire au lancement, rien d'autre à installer. L'exe s'appuie sur WebView2, déjà présent sous
Windows 11. Ne demande pas les droits administrateur et ne lance rien. Les versions des outils vont dans
.work\outils.txt, que tools\empaqueter.ps1 recopie dans BUILDINFO.txt.

    .\build.ps1
    .\build.ps1 -Vaultwarden .work\vaultwarden

Avec -Vaultwarden (le dossier que tools\vaultwarden.ps1 prépare), Vaultwarden et son interface web entrent dans
l'exe, et les textes de licence de ces deux composants rejoignent .work\sortie\. Sans lui, l'exe est compilé sans
Vaultwarden : c'est la compilation du développement et des tests.
#>
[CmdletBinding()]
param(
    [string]$Vaultwarden = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$racine = $PSScriptRoot
foreach ($outil in 'cargo', 'rustc', 'npm', 'node') {
    if (-not (Get-Command $outil -ErrorAction SilentlyContinue)) {
        throw "$outil est introuvable : installe Rust (rustup) et Node.js."
    }
}

# Les applis Aria se compilent pour Windows x64 avec MSVC (décision 0010). Un Rust installé en GNU échoue plus loin,
# sur un outil absent (dlltool) : on le dit tout de suite, avec la réparation.
if ($env:OS -eq 'Windows_NT') {
    $hoteRust = ((& rustc -vV) | Select-String '^host:\s*(\S+)').Matches | ForEach-Object { $_.Groups[1].Value }
    if ($hoteRust -and $hoteRust -notlike '*-windows-msvc') {
        throw ("Rust est installé pour $hoteRust ; les applis Aria demandent MSVC. Installe les Build Tools de " +
            "Visual Studio (composants VC.Tools.x86.x64 et un SDK Windows 11), puis : " +
            'rustup set default-host x86_64-pc-windows-msvc')
    }
}

# Vaultwarden à embarquer : le dossier de tools\vaultwarden.ps1, vérifié avant de rien compiler ni supprimer.
$dossierVaultwarden = $null
$releveVaultwarden = $null
if ($Vaultwarden) {
    if (-not (Test-Path -LiteralPath $Vaultwarden -PathType Container)) { throw "$Vaultwarden n'est pas un dossier : lance d'abord .\tools\vaultwarden.ps1." }
    $dossierVaultwarden = (Resolve-Path -LiteralPath $Vaultwarden).Path
    foreach ($nom in 'vaultwarden.exe.gz', 'web-vault.tar.gz', 'embarque.json') {
        $fichier = Join-Path $dossierVaultwarden $nom
        if (-not (Test-Path -LiteralPath $fichier -PathType Leaf) -or (Get-Item -LiteralPath $fichier).Length -eq 0) {
            throw "$nom est absent ou vide dans $dossierVaultwarden : lance d'abord .\tools\vaultwarden.ps1."
        }
    }
    $releveVaultwarden = Get-Content -LiteralPath (Join-Path $dossierVaultwarden 'embarque.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    if (-not $releveVaultwarden.vaultwarden.compile) {
        throw "$dossierVaultwarden vient d'une préparation sans compilation (embarque.json : compile = false) : refus de l'embarquer."
    }
}

$work = Join-Path $racine '.work'
$sortie = Join-Path $work 'sortie'
# Les fichiers joints à la release en plus du zip (tools\release-en-plus.txt) : ce script les pose ici, avant de
# compiler l'exe s'il doit porter leur taille et leur empreinte. Ils sont publiés tels quels.
$enPlus = Join-Path $work 'en-plus'
# Une jonction à la place d'un de ces dossiers mènerait la suppression qui suit hors du dépôt.
foreach ($d in $work, $sortie, $enPlus) {
    if ((Test-Path -LiteralPath $d) -and ((Get-Item -LiteralPath $d -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "$d est un lien ou une jonction : rien n'est supprimé. Retire-le, puis relance."
    }
}
foreach ($d in $sortie, $enPlus) { if (Test-Path -LiteralPath $d) { Remove-Item -LiteralPath $d -Recurse -Force } }
New-Item -ItemType Directory -Path $sortie -Force | Out-Null

# Lance un programme natif et s'arrête s'il échoue. Sous PowerShell 5.1, sa sortie d'erreur redirigée (cargo y écrit
# sa progression) arrêterait le script : on lit son code de retour à la place.
function Lancer([string]$quoi, [scriptblock]$commande) {
    $ErrorActionPreference = 'Continue'
    & $commande
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw "$quoi a échoué (code $code)." }
}

# Lit la version d'un outil sans jamais faire échouer le build.
function Version-De([scriptblock]$commande) {
    $ErrorActionPreference = 'Continue'
    $texte = "$(& $commande 2>$null)".Trim()
    $ErrorActionPreference = 'Stop'
    if ($texte) { return $texte }
    return 'inconnue'
}

Push-Location -LiteralPath (Join-Path $racine 'interface')
try {
    Lancer "L'installation des paquets de l'interface" { npm ci --no-audit --no-fund }
    Lancer "La compilation de l'interface" { npm run build }
}
finally { Pop-Location }

# ARIA_VAULTWARDEN dit à appli\build.rs quoi embarquer. Elle est toujours posée ou retirée ici, jamais héritée : une
# variable restée dans la session ne doit pas faire embarquer Vaultwarden sans que la commande le dise.
$ancienneVariable = $env:ARIA_VAULTWARDEN
if ($dossierVaultwarden) { $env:ARIA_VAULTWARDEN = $dossierVaultwarden } else { Remove-Item Env:ARIA_VAULTWARDEN -ErrorAction SilentlyContinue }
Push-Location -LiteralPath $racine
try {
    # custom-protocol : l'interface est embarquée dans l'exe au lieu d'être chargée depuis le serveur de développement.
    Lancer "La compilation d'Aria Vault" { cargo build --release --locked -p aria-appli --features custom-protocol }
}
finally {
    Pop-Location
    if ($null -ne $ancienneVariable) { $env:ARIA_VAULTWARDEN = $ancienneVariable } else { Remove-Item Env:ARIA_VAULTWARDEN -ErrorAction SilentlyContinue }
}

$cible = Join-Path $racine 'target'
if ($env:CARGO_TARGET_DIR) { $cible = $env:CARGO_TARGET_DIR }
$compile = Join-Path $cible 'release\aria-appli.exe'
if (-not (Test-Path -LiteralPath $compile)) { throw "aria-appli.exe est absent de $cible\release après la compilation." }
$exe = Join-Path $sortie 'Aria-Vault.exe'
Copy-Item -LiteralPath $compile -Destination $exe

# Les textes de licence de Vaultwarden (AGPL-3.0) et de son interface web (GPL-3.0) voyagent avec l'exe, à plat.
if ($dossierVaultwarden) {
    foreach ($licence in @(Get-ChildItem -LiteralPath $dossierVaultwarden -Filter 'LICENCE-*.txt' -File)) {
        Copy-Item -LiteralPath $licence.FullName -Destination $sortie
    }
}

$outils = @(
    "Rust : $(Version-De { rustc --version })",
    "Cargo : $(Version-De { cargo --version })",
    "Node.js : $(Version-De { node --version })",
    "npm : $(Version-De { npm --version })"
)
if ($releveVaultwarden) {
    $vw = $releveVaultwarden.vaultwarden
    $outils += "Vaultwarden : $($vw.version) (commit $($vw.commit))"
    $outils += "Interface web de Vaultwarden : $($releveVaultwarden.interfaceWeb.version)"
    $outils += "Rust de Vaultwarden : $($vw.rust)"
}
[IO.File]::WriteAllLines((Join-Path $work 'outils.txt'), [string[]]$outils, (New-Object Text.UTF8Encoding($false)))
Write-Host "Prêt : $exe ($([math]::Round((Get-Item -LiteralPath $exe).Length / 1MB, 1)) Mo)"
