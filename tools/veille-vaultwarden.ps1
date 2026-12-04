<#
.SYNOPSIS
Cherche une nouvelle version officielle de Vaultwarden et calcule la nouvelle épingle de tools\vaultwarden.json.

.DESCRIPTION
Lancé chaque jour par .github/workflows/veille-vaultwarden.yml, qui en tire une PR. Rend un objet :

    Nouveau        vrai si la version cherchée n'est pas celle de l'épingle
    Ancienne       la version épinglée
    Version        la version cherchée (la dernière release officielle de Vaultwarden, sauf -Version)
    Commit         le commit de cette version
    InterfaceWeb   la version de l'interface web que Vaultwarden y réclame
    Sha256         le SHA-256 de l'archive de cette interface web

Contrôles avant d'écrire quoi que ce soit : la version a la forme X.Y.Z ; son commit existe ; l'interface web
réclamée par docker\DockerSettings.yaml a une release publiée (ni brouillon, ni préversion) ; le SHA-256 de son
archive est le même dans l'API de GitHub et dans sha256sums.txt, publié avec elle ; la nouvelle épingle passe le
contrôle de forme de tools\vaultwarden.ps1 -Verifier. Une montée n'est jamais prise sans ces quatre accords.

Sans -Ecrire, rien n'est écrit. Avec -Ecrire, tools\vaultwarden.json prend la nouvelle épingle (si elle est nouvelle).
Dans GitHub Actions, écrit aussi « nouveau=… » et « version=… » dans GITHUB_OUTPUT.

Il a besoin de gh, connecté (en CI : GH_TOKEN). Il ne compile rien : la compilation est celle de vaultwarden.yml,
sur la PR.

.PARAMETER Version
Une version précise (X.Y.Z) au lieu de la dernière release officielle. Pour essayer la chaîne.

.PARAMETER Ecrire
Écrit la nouvelle épingle dans tools\vaultwarden.json.

.PARAMETER Resume
Fichier où écrire le résumé de la montée (Markdown), qui sert de corps à la PR.

.EXAMPLE
.\tools\veille-vaultwarden.ps1

.EXAMPLE
.\tools\veille-vaultwarden.ps1 -Version 1.37.4 -Ecrire -Resume .work\resume.md
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$Version = '',
    [switch]$Ecrire,
    [string]$Resume = ''
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$depotVaultwarden = 'dani-garcia/vaultwarden'
$depotInterface = 'dani-garcia/bw_web_builds'
$fichierEpingle = Join-Path $PSScriptRoot 'vaultwarden.json'

if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw 'gh est introuvable.' }

# Lance gh et rend sa sortie standard, une ligne par élément. Sous Windows PowerShell 5.1, la sortie d'erreur d'un
# programme natif arrêterait le script : on lit son code de retour à la place.
function Lire-Gh([string]$quoi, [string[]]$arguments) {
    $ErrorActionPreference = 'Continue'
    $lignes = @(& gh @arguments 2>$null)
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    if ($code -ne 0) { throw "$quoi a échoué (code $code)." }
    return $lignes
}

$epingle = Get-Content -LiteralPath $fichierEpingle -Raw -Encoding UTF8 | ConvertFrom-Json
$ancienne = [string]$epingle.vaultwarden.version

if (-not $Version) {
    $Version = (Lire-Gh 'La lecture de la dernière release de Vaultwarden' @('release', 'view', '-R', $depotVaultwarden, '--json', 'tagName', '--jq', '.tagName') | Select-Object -First 1).Trim()
}
if ($Version -cnotmatch '\A\d+\.\d+\.\d+\z') { throw "La version « $Version » n'a pas la forme X.Y.Z." }

$sortie = [pscustomobject]@{
    Nouveau = ($Version -ne $ancienne); Ancienne = $ancienne; Version = $Version
    Commit = $epingle.vaultwarden.commit; InterfaceWeb = $epingle.webVault.version; Sha256 = $epingle.webVault.sha256
}

function Ecrire-Sortie {
    # Dans GitHub Actions, la suite du workflow lit ces deux lignes.
    if ($env:GITHUB_OUTPUT) {
        Add-Content -LiteralPath $env:GITHUB_OUTPUT -Value "nouveau=$("$($sortie.Nouveau)".ToLowerInvariant())", "version=$($sortie.Version)" -Encoding UTF8
    }
}

if (-not $sortie.Nouveau) {
    Write-Host "Vaultwarden $Version est déjà la version épinglée : rien à faire."
    Ecrire-Sortie
    return $sortie
}

Write-Host "Vaultwarden $Version est nouvelle (épinglée : $ancienne)."

# 1. Le commit de cette version (l'API suit un tag annoté jusqu'au commit).
$commit = (Lire-Gh "La lecture du commit de Vaultwarden $Version" @('api', "repos/$depotVaultwarden/commits/$Version", '--jq', '.sha') | Select-Object -First 1).Trim()
if ($commit -cnotmatch '\A[0-9a-f]{40}\z') { throw "Le commit de Vaultwarden $Version n'a pas la forme attendue : « $commit »." }

# 2. L'interface web que cette version de Vaultwarden réclame.
$reglages = (Lire-Gh "La lecture de docker\DockerSettings.yaml de Vaultwarden $Version" @('api', "repos/$depotVaultwarden/contents/docker/DockerSettings.yaml?ref=$commit", '-H', 'Accept: application/vnd.github.raw')) -join "`n"
if (-not ($reglages -match '(?m)^vault_version:\s*"?([^"\s]+)')) { throw "vault_version est introuvable dans docker\DockerSettings.yaml de Vaultwarden $Version." }
$versionInterface = $Matches[1]
if ($versionInterface -cnotmatch '\Av\d{4}\.\d+\.\d+\z') { throw "La version de l'interface web « $versionInterface » n'a pas la forme attendue." }

# 3. Sa release : publiée, et le SHA-256 de son archive d'accord entre l'API et sha256sums.txt.
$archive = "bw_web_$versionInterface.tar.gz"
$release = (Lire-Gh "La lecture de la release $versionInterface de l'interface web" @('api', "repos/$depotInterface/releases/tags/$versionInterface")) -join "`n" | ConvertFrom-Json
if ($release.draft -or $release.prerelease) { throw "La release $versionInterface de l'interface web est un brouillon ou une préversion : refus." }
$actifArchive = @($release.assets | Where-Object { $_.name -ceq $archive }) | Select-Object -First 1
$actifSommes = @($release.assets | Where-Object { $_.name -ceq 'sha256sums.txt' }) | Select-Object -First 1
if (-not $actifArchive -or -not $actifSommes) { throw "La release $versionInterface de l'interface web n'a pas $archive et sha256sums.txt." }
$empreinteApi = ([string]$actifArchive.digest) -replace '^sha256:', ''
$ProgressPreference = 'SilentlyContinue'
$sommes = (Invoke-WebRequest -Uri $actifSommes.browser_download_url -UseBasicParsing -TimeoutSec 120).Content
if ($sommes -is [byte[]]) { $sommes = [Text.Encoding]::UTF8.GetString($sommes) }
$empreinteSommes = ''
foreach ($ligne in ($sommes -split "`r?`n")) {
    if ($ligne -match ('\A([0-9a-fA-F]{64})\s+' + [regex]::Escape($archive) + '\s*\z')) { $empreinteSommes = $Matches[1].ToLowerInvariant() }
}
if ($empreinteApi -cnotmatch '\A[0-9a-f]{64}\z') { throw "L'API de GitHub ne donne pas de SHA-256 pour $archive." }
if ($empreinteSommes -ne $empreinteApi) { throw "Le SHA-256 de $archive diffère : API $empreinteApi, sha256sums.txt « $empreinteSommes ». Refus." }

# 4. La nouvelle épingle, dans le même format que l'actuelle (deux espaces, fin de ligne LF).
$nouvelle = @"
{
  "vaultwarden": {
    "depot": "https://github.com/$depotVaultwarden",
    "version": "$Version",
    "commit": "$commit"
  },
  "webVault": {
    "depot": "https://github.com/$depotInterface",
    "version": "$versionInterface",
    "archive": "$archive",
    "sha256": "$empreinteApi"
  }
}
"@
$nouvelle = ($nouvelle -replace "`r`n", "`n").TrimEnd("`n") + "`n"

$sortie.Version = $Version
$sortie.Commit = $commit
$sortie.InterfaceWeb = $versionInterface
$sortie.Sha256 = $empreinteApi

if ($Ecrire) {
    $ancienTexte = [IO.File]::ReadAllText($fichierEpingle, [Text.Encoding]::UTF8)
    [IO.File]::WriteAllText($fichierEpingle, $nouvelle, (New-Object Text.UTF8Encoding($false)))
    # La nouvelle épingle doit passer le contrôle de forme du dépôt ; sinon l'ancienne est remise.
    & (Join-Path $PSScriptRoot 'vaultwarden.ps1') -Verifier | Out-Null
    if ($LASTEXITCODE -ne 0) {
        [IO.File]::WriteAllText($fichierEpingle, $ancienTexte, (New-Object Text.UTF8Encoding($false)))
        throw 'La nouvelle épingle ne passe pas le contrôle de forme : l''ancienne est remise.'
    }
    Write-Host "tools\vaultwarden.json : Vaultwarden $Version, interface web $versionInterface."
}

if ($Resume) {
    $interfaceChangee = ($versionInterface -ne $epingle.webVault.version)
    $lignes = @(
        "Vaultwarden passe de **$ancienne** à **$Version**.",
        '',
        "- Version officielle : https://github.com/$depotVaultwarden/releases/tag/$Version (commit ``$commit``)",
        "- Interface web : $versionInterface$(if ($interfaceChangee) { " (était $($epingle.webVault.version))" } else { ' (inchangée)' }), SHA-256 ``$empreinteApi``, identique dans l'API de GitHub et dans ``sha256sums.txt``",
        '',
        '## Ce que cette PR change',
        '',
        'L''épingle de `tools/vaultwarden.json`, et rien d''autre. Elle ne publie rien : une nouvelle version d''Aria Vault passe par une PR de release (numéro et notes), puis un tag.',
        '',
        '## Pour lancer les contrôles',
        '',
        'Cette PR a été ouverte par un workflow : GitHub n''y lance aucun contrôle tout seul, et `main` les exige. Pousse un commit vide sur sa branche, depuis ton poste, pour les lancer :',
        '',
        '```powershell',
        "git fetch origin veille/vaultwarden-$Version",
        "git switch -c essai-veille origin/veille/vaultwarden-$Version",
        'git commit --allow-empty -m "Lancer les contrôles"',
        "git push origin essai-veille:veille/vaultwarden-$Version",
        '```',
        '',
        '## À regarder avant de fusionner',
        '',
        '- Les notes de la version officielle ci-dessus (changements de configuration, de base de données).',
        '- Le passage du workflow `Vaultwarden` sur cette PR : il compile cette version avec OpenSSL statique.',
        '',
        '_PR ouverte par la veille quotidienne de Vaultwarden (`tools/veille-vaultwarden.ps1`)._'
    )
    [IO.File]::WriteAllText($Resume, (($lignes -join "`n") + "`n"), (New-Object Text.UTF8Encoding($false)))
}

Ecrire-Sortie
return $sortie
