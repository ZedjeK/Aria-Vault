<#
.SYNOPSIS
Essaie le zip d'une version dans Windows Sandbox, de l'installation à la désinstallation, et rend le bilan.

.DESCRIPTION
Fichier du socle commun : le même dans toutes les applis et dans le dépôt modèle.

Prépare un dossier neuf dans .work\bac\, y copie le zip et les scripts, joue le passage à blanc sur ce poste, puis
attend son tour, ouvre le bac, suit le passage et rend les contrôles manqués. Le code de retour est 1 si un contrôle a
manqué ou si le passage n'est pas allé au bout.

Sur ce poste, il n'écrit que dans .work\bac\ et dans la file d'attente commune à toutes les applis
(%TEMP%\file-bac\attente.txt) : un seul bac tourne à la fois. Il n'arrête que le bac qu'il a ouvert. Tout part de copies :
l'exe et le script peuvent changer dans le dépôt pendant le passage. Une compilation, elle, fausserait les délais.

Le cycle joué est décrit dans essai-bac-passage.ps1. Ce qui est propre à l'appli va dans tools\essai-bac-appli.ps1.

Il faut Windows Pro avec Windows Sandbox activé, et WebView2 sur ce poste.

    .\tools\essai-bac.ps1 -Zip .work\essai-v1.2.0\Aria-Nom-1.2.0.zip -Montrer
    .\tools\essai-bac.ps1 -Zip .work\essai-v1.2.0\Aria-Nom-1.2.0.zip -Ancien .work\Aria-Nom-1.1.0.zip

.EXAMPLE
.\tools\essai-bac.ps1 -Zip .work\Aria-Nom-1.2.0.zip -Etapes clavier, pages -Minutes 10
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    # Le zip à essayer, « Aria-Nom-X.Y.Z.zip » ; son .sha256 est vérifié s'il est à côté.
    [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string]$Zip,
    # Le zip de la version d'avant : le passage l'installe, puis la met à jour.
    [string]$Ancien,
    # Des morceaux de nom d'étapes, pour n'en rejouer que quelques-unes ; celles dont la suite dépend restent.
    [string[]]$Etapes = @(),
    # Des fichiers à copier dans le bac pour le scénario de l'appli, qui les lit dans $entree. Jamais un vrai secret.
    [string[]]$Fichiers = @(),
    # La durée prévue. Au double, plus dix minutes, le bac est arrêté.
    [ValidateRange(1, 120)][int]$Minutes = 20,
    # Donne le réseau au bac ; sans lui, une connexion de l'appli échoue, comme sur un PC hors ligne.
    [switch]$Reseau,
    # Une appli élevée en permanence ; lu tout seul dans appli\src.
    [switch]$Elevee,
    # La PR que ce passage débloque : de moins de 15 minutes, il passe alors devant les autres.
    [string]$PR,
    # Prépare tout et joue le passage à blanc, sans ouvrir le bac.
    [switch]$Montrer
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$racine = Split-Path -Parent $PSScriptRoot
$utf8 = New-Object Text.UTF8Encoding $false

# « Aria-Nom-1.2.0.zip » : le nom de l'appli et sa version.
function Lire-NomZip([string]$chemin) {
    $nom = Split-Path -Leaf $chemin
    if ($nom -notmatch '\A(Aria-[A-Za-z0-9]+)-(\d+\.\d+\.\d+(?:-essai\.\d+)?)\.zip\z') {
        throw "$nom n'est pas le zip d'une version : son nom doit être « Aria-Nom-X.Y.Z.zip », celui que fait .\build.ps1."
    }
    return [pscustomobject]@{ Nom = $Matches[1]; Version = $Matches[2]; Fichier = $nom }
}

# Le fichier .wsb : l'entrée et WebView2 en lecture seule, les résultats seuls en écriture.
function Ecrire-Configuration([string]$entree, [string]$moteur, [string]$resultats, [bool]$avecReseau) {
    $e = { param($texte) [Security.SecurityElement]::Escape($texte) }
    $dossier = '    <MappedFolder><HostFolder>{0}</HostFolder><SandboxFolder>{1}</SandboxFolder><ReadOnly>{2}</ReadOnly></MappedFolder>'
    return @(
        '<Configuration>'
        '  <VGpu>Disable</VGpu>'
        "  <Networking>$(if ($avecReseau) { 'Enable' } else { 'Disable' })</Networking>"
        '  <ClipboardRedirection>Disable</ClipboardRedirection>'
        '  <PrinterRedirection>Disable</PrinterRedirection>'
        '  <AudioInput>Disable</AudioInput>'
        '  <VideoInput>Disable</VideoInput>'
        '  <MappedFolders>'
        $dossier -f (& $e $entree), 'C:\essai\entree', 'true'
        $dossier -f (& $e $moteur), 'C:\essai\webview2', 'true'
        $dossier -f (& $e $resultats), 'C:\essai\resultats', 'false'
        '  </MappedFolders>'
        '  <LogonCommand><Command>powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\essai\entree\essai-bac-passage.ps1</Command></LogonCommand>'
        '</Configuration>'
    ) -join "`r`n"
}

# Ce que dit un bilan. Un passage sans FIN, arrêté en route ou sans un seul contrôle joué ne prouve rien.
function Juger-Passage([string[]]$lignes, [switch]$ABlanc) {
    $manques = @($lignes | Where-Object { $_ -match '^\S+ (ECHEC|ARRET) ' })
    $joues = @($lignes | Where-Object { $_ -match $(if ($ABlanc) { '^\S+ BLANC ' } else { '^\S+ OK ' }) })
    $fini = @($lignes | Where-Object { $_ -match '^\S+ FIN$' }).Count -gt 0
    return [pscustomobject]@{
        Reussi  = $fini -and $manques.Count -eq 0 -and $joues.Count -gt 0
        Fini    = $fini
        Joues   = $joues.Count
        Manques = $manques
    }
}
# Le bilan s'écrit pendant qu'on le lit : la lecture partage le fichier.
function Lire-Bilan([string]$dossier) {
    $chemin = Join-Path $dossier 'resultats.txt'
    if (-not (Test-Path -LiteralPath $chemin)) { return @() }
    try {
        $flux = New-Object IO.FileStream $chemin, ([IO.FileMode]::Open), ([IO.FileAccess]::Read), ([IO.FileShare]::ReadWrite)
        try { return @((New-Object IO.StreamReader $flux, $utf8).ReadToEnd() -split "`r?`n" | Where-Object { $_ }) }
        finally { $flux.Dispose() }
    }
    catch { return @() }
}

# Les lignes de la file dont le lanceur tourne encore, dans l'ordre de passage ; un numéro de processus repris par un
# autre programme a démarré après sa ligne. Le format est commun à toutes les applis : il ne change pas d'ici.
function Lire-File([string]$file) {
    Get-Content -LiteralPath $file -Encoding UTF8 -ErrorAction SilentlyContinue | Sort-Object | Where-Object {
        $_ -match '^[12] (\d{4}-\S+) (\d+) \|' -and (Get-Process -Id $Matches[2] -ErrorAction SilentlyContinue |
                Where-Object StartTime -LT ([datetime]$Matches[1]).AddSeconds(1)) }
}
# L'identifiant du bac ouvert, ou rien ; $LASTEXITCODE dit si la lecture a réussi.
function Lire-Bac { return [regex]::Match((wsb list | Out-String), '[0-9a-f-]{36}').Value }

# Attend son tour, ouvre le bac, le suit jusqu'à FIN et l'arrête. Rend « fini », ou ce qui l'a empêché.
function Jouer-Bac([string]$appli, [string]$configuration, [string]$resultats, [int]$duree, [string]$motif) {
    $file = Join-Path $env:TEMP 'file-bac\attente.txt'
    $null = New-Item -ItemType Directory -Path (Split-Path $file) -Force
    $rang = if ($motif -and $duree -lt 15) { 1 } else { 2 }
    $ligne = "$rang $(Get-Date -Format s) $PID | $appli | $duree min | $motif"
    $mien = ''; $arrete = $false
    try {
        $fin = (Get-Date).AddHours(2); $vides = 0; $dit = ''
        while ($vides -lt 5) {
            if ((Get-Date) -gt $fin) { return 'occupé' }
            $attente = @(Lire-File $file); $bac = Lire-Bac
            if ($LASTEXITCODE -ne 0) { return 'illisible' }
            if ($attente -notcontains $ligne) { Add-Content -LiteralPath $file -Value $ligne -Encoding UTF8 -ErrorAction SilentlyContinue }
            if ($bac -or $attente.Count -eq 0 -or $attente[0] -ne $ligne) { $vides = 0 } else { $vides++ }
            $devant = @($attente | Where-Object { $_ -ne $ligne -and $_ -lt $ligne } | ForEach-Object { ($_ -split ' \| ')[1] }) -join ', '
            $etat = if ($devant) { "Avant ce passage : $devant." } elseif ($bac) { 'Un bac est ouvert : attente de sa fin.' } else { 'La place est libre.' }
            if ($etat -ne $dit) { Write-Host $etat; $dit = $etat }
            if ($vides -lt 5) { Start-Sleep -Seconds 30 }
        }
        $compile = @(Get-Process -Name cargo, rustc -ErrorAction SilentlyContinue)
        if ($compile.Count -gt 0) { Write-Warning 'Une compilation tourne sur ce poste : les délais relevés seront faussés.' }
        Start-Process -FilePath "$env:windir\System32\WindowsSandbox.exe" -ArgumentList "`"$configuration`""
        $fin = (Get-Date).AddMinutes(5)
        while (-not $mien) {
            if ((Get-Date) -gt $fin) { return 'pas ouvert' }
            Start-Sleep -Seconds 10; $mien = Lire-Bac
        }
        Write-Host "Bac ouvert, $duree minutes prévues."
        $fin = (Get-Date).AddMinutes(2 * $duree + 10)
        while ($true) {
            if ((Juger-Passage (Lire-Bilan $resultats)).Fini) { return 'fini' }
            $bac = Lire-Bac
            if ($LASTEXITCODE -eq 0 -and $bac -ne $mien) { $arrete = $true; return 'fermé avant la fin' }
            if ((Get-Date) -gt $fin) { return 'arrêté de force, trop long' }
            Start-Sleep -Seconds 10
        }
    }
    finally {
        # Arrêté d'ici plutôt que du dedans : un arrêt lancé dans le bac rouvre parfois une session vide.
        if ($mien -and -not $arrete) { $null = wsb stop --id $mien }
        Set-Content -LiteralPath $file -Value @(Lire-File $file | Where-Object { $_ -ne $ligne }) -Encoding UTF8
    }
}

# --- Préparation ----------------------------------------------------------------------------------------------------
$neuf = Lire-NomZip $Zip
$avant = if ($Ancien) { Lire-NomZip $Ancien } else { $null }
foreach ($chemin in @($Zip, $Ancien) + $Fichiers) {
    if ($chemin -and -not (Test-Path -LiteralPath $chemin -PathType Leaf)) { throw "Fichier introuvable : $chemin" }
}
if ($avant -and $avant.Nom -ne $neuf.Nom) { throw "$($avant.Fichier) et $($neuf.Fichier) ne sont pas de la même appli." }
if ($avant -and $avant.Version -eq $neuf.Version) { throw "Les deux zips portent la version $($neuf.Version)." }

$sourcesAppli = Join-Path $racine 'appli\src'
if (-not $Elevee -and (Test-Path -LiteralPath $sourcesAppli)) {
    $Elevee = @(Get-ChildItem -LiteralPath $sourcesAppli -Recurse -File -Filter *.rs |
            Where-Object { [IO.File]::ReadAllText($_.FullName) -match '(?m)^\s*\.elevee_en_permanence\(\)' }).Count -gt 0
}

$moteurs = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\EdgeWebView\Application'
$moteur = @(Get-ChildItem -LiteralPath $moteurs -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '\A\d+(\.\d+){3}\z' -and (Test-Path -LiteralPath (Join-Path $_.FullName 'msedgewebview2.exe')) } |
        Sort-Object { [version]$_.Name } -Descending) | Select-Object -First 1
if (-not $moteur) { throw "WebView2 est introuvable dans $moteurs : le bac, qui n'en a pas, ne peut pas en recevoir un." }

$dossier = Join-Path $racine ".work\bac\$($neuf.Version)-$(Get-Date -Format 'yyyyMMdd-HHmmss')"
$entree = Join-Path $dossier 'entree'
$blanc = Join-Path $dossier 'blanc'
$resultats = Join-Path $dossier 'resultats'
$null = New-Item -ItemType Directory -Path $entree, $blanc, $resultats -Force

$aCopier = @($Zip, $Ancien) + $Fichiers + @('essai-bac-outils.ps1', 'essai-bac-passage.ps1' | ForEach-Object { Join-Path $PSScriptRoot $_ })
$scenario = Join-Path $PSScriptRoot 'essai-bac-appli.ps1'
if (Test-Path -LiteralPath $scenario) { $aCopier += $scenario }
foreach ($chemin in $aCopier | Where-Object { $_ }) {
    Copy-Item -LiteralPath $chemin -Destination $entree
    if ($chemin -like '*.zip' -and (Test-Path -LiteralPath "$chemin.sha256")) { Copy-Item -LiteralPath "$chemin.sha256" -Destination $entree }
}
$passage = [ordered]@{
    nom             = $neuf.Nom
    version         = $neuf.Version
    zip             = $neuf.Fichier
    versionAncienne = $(if ($avant) { $avant.Version } else { '' })
    zipAncien       = $(if ($avant) { $avant.Fichier } else { '' })
    elevee          = [bool]$Elevee
    # Par -File, « -Etapes a,b » arrive en un seul texte.
    etapes          = @($Etapes | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
}
[IO.File]::WriteAllText((Join-Path $entree 'passage.json'), ($passage | ConvertTo-Json -Depth 4), $utf8)
$configuration = Join-Path $dossier 'passage.wsb'
[IO.File]::WriteAllText($configuration, (Ecrire-Configuration $entree $moteur.FullName $resultats $Reseau), $utf8)

# --- À blanc --------------------------------------------------------------------------------------------------------
# Par Windows PowerShell 5.1, le seul du bac : une faute du script s'y voit avant d'avoir pris la place d'un autre.
Write-Host "$($neuf.Nom) $($neuf.Version)$(if ($avant) { ", depuis la $($avant.Version)" })$(if ($Elevee) { ', appli élevée' }) : essai à blanc..."
& "$env:windir\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy RemoteSigned -File (Join-Path $entree 'essai-bac-passage.ps1') -Resultats $blanc -Moteur $moteur.FullName -Montrer | Out-Null
$essai = Juger-Passage (Lire-Bilan $blanc) -ABlanc
if (-not $essai.Reussi) {
    $essai.Manques | ForEach-Object { Write-Host "  $_" }
    throw "L'essai à blanc a échoué : le bac n'a pas été ouvert. Détail dans $blanc"
}
Write-Host "Essai à blanc : $($essai.Joues) contrôles prévus, aucune faute du script."
if ($Montrer) { Write-Host "Le bac n'a pas été ouvert. Préparé dans $dossier"; return }

# --- Dans le bac ----------------------------------------------------------------------------------------------------
if (-not (Get-Command wsb -ErrorAction SilentlyContinue) -or -not (Test-Path -LiteralPath "$env:windir\System32\WindowsSandbox.exe")) {
    throw 'Windows Sandbox manque sur ce poste (Windows Pro, fonctionnalité « Windows Sandbox ») : rien n''a été essayé.'
}
$issue = Jouer-Bac $neuf.Nom $configuration $resultats $Minutes $PR
$jugement = Juger-Passage (Lire-Bilan $resultats)
Write-Host "Passage $issue : $($jugement.Joues) contrôles réussis, $($jugement.Manques.Count) manqués."
$jugement.Manques | ForEach-Object { Write-Host "  $_" }
Write-Host "Preuves, photos à regarder comprises : $resultats"
if (-not $jugement.Reussi) { exit 1 }
