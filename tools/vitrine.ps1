<#
.SYNOPSIS
Tient à jour la vitrine GitHub d'une appli Aria : description, site web et sujets (topics) du dépôt, d'après sa
fiche projet ; signale l'image de partage qui n'est pas posée.

.DESCRIPTION
La fiche projet (docs\FICHE.md) est la seule source :
  description du dépôt   la ligne « Promesse » ;
  site web               la page de la dernière version, https://github.com/<dépôt>/releases/latest ;
  sujets (topics)        ceux du socle (windows, windows-11, rust, tauri, svelte, desktop-app), plus ceux de la ligne
                         « Topics GitHub ». Un sujet d'une ancienne stack (golang, wails, python…) est retiré ; un
                         sujet ajouté à la main, qui n'est ni l'un ni l'autre, reste.

L'image de partage (docs\apercu-github.png, tirée par tools\icone.ps1) ne se pose que sur le site de GitHub : le
script dit seulement si elle manque, et comment la poser.

Le script lit l'état du dépôt, affiche ce qu'il changerait, et n'écrit qu'après ton accord. L'état d'avant est
enregistré à chaque lancement dans .work\vitrine-avant-<date>.json.

    .\tools\vitrine.ps1              affiche le plan et demande confirmation
    .\tools\vitrine.ps1 -Montrer     essai à blanc : le plan et ce qui serait envoyé, sans rien écrire
    .\tools\vitrine.ps1 -Oui         applique le plan sans question (session sans console)
    .\tools\vitrine.ps1 -Voulu       la vitrine voulue d'après la fiche, sans rien lire sur GitHub

Il a besoin de gh, connecté avec un compte qui administre le dépôt.

Retour arrière : l'état d'avant donne la description, le site et les sujets d'origine, à renvoyer avec
gh repo edit --description, --homepage, --add-topic et --remove-topic.
#>
[CmdletBinding()]
param(
    # Le dépôt visé (proprietaire/nom) ; sans lui, celui de ce script.
    [string]$Depot,
    # Essai à blanc : le plan et les corps qui seraient envoyés. Rien n'est demandé ni écrit sur GitHub.
    [switch]$Montrer,
    # Applique le plan sans poser la question, pour une session où elle ne peut pas se poser.
    [switch]$Oui,
    # Renvoie la vitrine voulue d'après la fiche, sans lire ni écrire sur GitHub (pour les tests).
    [switch]$Voulu
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$racine = Split-Path -Parent $PSScriptRoot

# Les sujets que toute appli Aria porte : sa plateforme et sa stack (décision 0001).
$sujetsDuSocle = @('windows', 'windows-11', 'rust', 'tauri', 'svelte', 'desktop-app')
# Les sujets des anciennes stacks de la famille : une appli passée au socle ne les porte plus.
$sujetsPerimes = @('golang', 'go', 'wails', 'python', 'pyinstaller', 'pyside6', 'qt', 'dotnet', 'csharp', 'wpf',
    'winforms', 'electron', 'nodejs', 'javascript')

# La promesse et les sujets propres à l'appli, lus dans les lignes du tableau de la fiche.
function Lire-Fiche([string]$chemin) {
    if (-not (Test-Path -LiteralPath $chemin -PathType Leaf)) { throw "docs\FICHE.md est introuvable." }
    $lignes = [IO.File]::ReadAllLines($chemin, [Text.Encoding]::UTF8)
    $promesse = $null
    $sujets = New-Object Collections.Generic.List[string]
    $sujetsARenseigner = $false
    foreach ($ligne in $lignes) {
        $cellules = @($ligne -split '\|')
        if ($cellules.Count -lt 4) { continue }
        $nom = $cellules[1].Trim()
        $valeur = (($cellules[2..($cellules.Count - 2)]) -join '|').Trim()
        if ($nom -eq 'Promesse') { $promesse = $valeur }
        elseif ($nom -eq 'Topics GitHub') {
            $sujetsARenseigner = $valeur -match '(?i)à renseigner'
            if (-not $sujetsARenseigner) {
                foreach ($trouve in [regex]::Matches($valeur, '`([^`]+)`')) {
                    $sujet = $trouve.Groups[1].Value.Trim()
                    # La règle de GitHub : minuscules, chiffres et tirets, 50 caractères au plus.
                    if ($sujet -cnotmatch '\A[a-z0-9][a-z0-9-]{0,49}\z') {
                        throw "Topics GitHub : « $sujet » n'est pas un sujet valide (minuscules, chiffres et tirets)."
                    }
                    if (-not $sujets.Contains($sujet)) { $sujets.Add($sujet) }
                }
            }
        }
    }
    if (-not $promesse -or $promesse -match '\{\{') {
        throw "La fiche n'a pas de promesse : lance ce script dans une appli créée par init.ps1."
    }
    return [pscustomobject]@{ Promesse = $promesse; Sujets = $sujets.ToArray(); SujetsARenseigner = $sujetsARenseigner }
}

# Les sujets à poser : ceux d'avant sans les périmés, plus ceux du socle et de la fiche. L'ordre d'avant est gardé.
function Lister-SujetVoulu([string[]]$avant, [string[]]$deLaFiche) {
    $voulus = New-Object Collections.Generic.List[string]
    foreach ($sujet in @($avant) + $sujetsDuSocle + @($deLaFiche)) {
        if ($null -eq $sujet -or $sujet -eq '' -or $sujetsPerimes -contains $sujet -or $voulus.Contains($sujet)) { continue }
        $voulus.Add($sujet)
    }
    return , $voulus.ToArray()
}

$fiche = Lire-Fiche (Join-Path (Join-Path $racine 'docs') 'FICHE.md')

if (-not $Depot) {
    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw "gh est introuvable. Précise le dépôt : -Depot proprietaire/nom" }
    # Sans -Depot, c'est le dépôt de ce script qui est visé, quel que soit le dossier d'où il est lancé.
    Push-Location -LiteralPath $racine
    try { $Depot = "$(gh repo view --json nameWithOwner --jq .nameWithOwner)".Trim() }
    finally { Pop-Location }
}
if ($Depot -notmatch '\A[\w.-]+/[\w.-]+\z') { throw "Dépôt introuvable. Précise-le : -Depot proprietaire/nom" }
$site = "https://github.com/$Depot/releases/latest"

if ($Voulu) {
    return [pscustomobject]@{
        Depot       = $Depot
        Description = $fiche.Promesse
        Site        = $site
        Sujets      = (Lister-SujetVoulu @() $fiche.Sujets)
    }
}

if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw "gh est introuvable." }

# Appel en lecture : renvoie l'objet JSON. Toute erreur (réseau, droits, quota) arrête le script.
function Lire([string[]]$arguments) {
    # Sous PowerShell 5.1, une sortie d'erreur de gh redirigée arrêterait le script : on la lit comme une réponse.
    $ErrorActionPreference = 'Continue'
    # gh écrit en UTF-8 : sans ce réglage, une console dans une autre page de codes (850) en abîmerait les accents.
    $encodage = [Console]::OutputEncoding
    try {
        [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
        $tout = @(& gh @arguments 2>&1)
        $code = $LASTEXITCODE
    }
    finally { [Console]::OutputEncoding = $encodage }
    $erreurs = @($tout | Where-Object { $_ -is [Management.Automation.ErrorRecord] } | ForEach-Object { "$_" })
    $sortie = @($tout | Where-Object { $_ -isnot [Management.Automation.ErrorRecord] })
    if ($code -ne 0) { throw "Lecture impossible : gh $($arguments -join ' ') ($($erreurs -join ' '))" }
    return (($sortie -join "`n") | ConvertFrom-Json)
}

# Appel en écriture, avec un corps JSON passé par fichier (les guillemets d'un JSON passé en argument se perdent
# sous PowerShell 5.1).
function Ecrire([string]$methode, [string]$chemin, $corps) {
    $fichier = Join-Path $racine '.work\vitrine-corps.json'
    [IO.File]::WriteAllText($fichier, ($corps | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding($false)))
    try {
        gh api -X $methode $chemin --input $fichier | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "GitHub a refusé : $methode $chemin" }
    }
    finally { Remove-Item -LiteralPath $fichier -Force -ErrorAction SilentlyContinue }
}

# ----- État des lieux, en lecture seule -----

Write-Host "Dépôt : $Depot"
$depotLu = Lire @('api', "repos/$Depot")
$proprietaire, $nom = $Depot -split '/', 2
$requete = 'query($o: String!, $n: String!) { repository(owner: $o, name: $n) { usesCustomOpenGraphImage } }'
$graphe = Lire @('api', 'graphql', '-f', "query=$requete", '-f', "o=$proprietaire", '-f', "n=$nom")
$imagePosee = [bool]$graphe.data.repository.usesCustomOpenGraphImage

$descriptionAvant = [string]$depotLu.description
$siteAvant = [string]$depotLu.homepage
$sujetsAvant = @($depotLu.topics | Where-Object { $_ })

New-Item -ItemType Directory -Path (Join-Path $racine '.work') -Force | Out-Null
$maintenant = Get-Date
$avant = [ordered]@{
    date = $maintenant.ToString('s'); depot = $Depot; description = $descriptionAvant; homepage = $siteAvant
    topics = $sujetsAvant; usesCustomOpenGraphImage = $imagePosee
}
# Un fichier par lancement : relancer le script pour vérifier ne doit pas écraser l'état d'avant un changement.
$relatifAvant = ".work\vitrine-avant-$($maintenant.ToString('yyyy-MM-ddTHH-mm-ss')).json"
[IO.File]::WriteAllText((Join-Path $racine $relatifAvant), ($avant | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding($false)))

$plan = New-Object Collections.Generic.List[object]
function Prevoir([string]$titre, [scriptblock]$action, $corps) {
    $script:plan.Add([pscustomobject]@{ Titre = $titre; Action = $action; Corps = $corps })
}

# 1. Description et site web.
$corpsDepot = [ordered]@{}
if ($descriptionAvant -ceq $fiche.Promesse) { Write-Host "  déjà en place : description = promesse de la fiche" }
else { $corpsDepot.description = $fiche.Promesse }
if ($siteAvant -eq $site) { Write-Host "  déjà en place : site web = $site" }
else { $corpsDepot.homepage = $site }
if ($corpsDepot.Count -gt 0) {
    $titre = 'Description et site web : ' + (@($corpsDepot.Keys) -join ', ')
    Prevoir $titre { Ecrire 'PATCH' "repos/$Depot" $corpsDepot } $corpsDepot
}

# 2. Sujets (topics).
if ($fiche.SujetsARenseigner) {
    Write-Host "  à savoir : la ligne « Topics GitHub » de la fiche est encore à renseigner ; seuls ceux du socle sont posés." -ForegroundColor Yellow
}
$sujetsVoulus = Lister-SujetVoulu $sujetsAvant $fiche.Sujets
$retires = @($sujetsAvant | Where-Object { $sujetsVoulus -notcontains $_ })
$ajoutes = @($sujetsVoulus | Where-Object { $sujetsAvant -notcontains $_ })
if ($sujetsVoulus.Count -gt 20) { throw "GitHub accepte 20 sujets au plus ; il y en aurait $($sujetsVoulus.Count)." }
if ($retires.Count -eq 0 -and $ajoutes.Count -eq 0) { Write-Host "  déjà en place : sujets ($($sujetsAvant -join ', '))" }
else {
    $detail = @()
    if ($ajoutes.Count -gt 0) { $detail += "ajoutés : $($ajoutes -join ', ')" }
    if ($retires.Count -gt 0) { $detail += "retirés (ancienne stack) : $($retires -join ', ')" }
    $corpsSujets = @{ names = $sujetsVoulus }
    Prevoir "Sujets : $($detail -join ' ; ')" { Ecrire 'PUT' "repos/$Depot/topics" $corpsSujets } $corpsSujets
}

# 3. Image de partage : seul geste qui ne se fait que sur le site.
if ($imagePosee) { Write-Host "  déjà en place : image de partage personnalisée" }
else {
    Write-Host "  À FAIRE À LA MAIN : l'image de partage n'est pas posée. Ouvre les réglages du dépôt :" -ForegroundColor Yellow
    Write-Host "    gh browse --settings --repo $Depot"
    Write-Host "    puis « Social preview », « Edit », « Upload an image… », et choisis docs\apercu-github.png."
}

# ----- Plan, accord, application -----

Write-Host ""
Write-Host "État d'avant enregistré dans $relatifAvant."
Write-Host ""

if ($plan.Count -eq 0) {
    Write-Host "Rien à changer." -ForegroundColor Cyan
    exit 0
}

Write-Host "Ce script va faire $($plan.Count) changement(s) sur $Depot :"
$n = 0
foreach ($etape in $plan) { $n++; Write-Host "  $n. $($etape.Titre)" }
Write-Host ""
if ($Montrer) {
    foreach ($etape in $plan) {
        Write-Host "Ce qui serait envoyé pour : $($etape.Titre)"
        Write-Host ($etape.Corps | ConvertTo-Json -Depth 5)
        Write-Host ""
    }
    Write-Host "Essai à blanc : rien n'a été modifié." -ForegroundColor Cyan
    exit 0
}
if ($Oui) { Write-Host "-Oui : application sans question." }
else {
    try { $reponse = "$(Read-Host 'Appliquer ? (o/N)')".Trim() }
    catch { throw 'La question ne peut pas se poser ici : relance avec -Oui.' }
    if ($reponse -notmatch '^[oO]') {
        Write-Host "Rien n'a été modifié."
        exit 0
    }
}

foreach ($etape in $plan) {
    Write-Host "  $($etape.Titre)..."
    & $etape.Action
}
Write-Host "Vitrine à jour. Pour vérifier : .\tools\vitrine.ps1 -Montrer" -ForegroundColor Cyan
