<#
.SYNOPSIS
Relève les connexions réseau d'une appli Aria et de ses processus WebView2, sur un profil à part : de quoi vérifier
« tout en local » avant une release.

.DESCRIPTION
Le script lance l'exe avec un profil jetable (la variable USERPROFILE pointe vers un dossier neuf : tes données ne
sont ni lues ni modifiées), puis relève toutes les connexions TCP de l'exe et de ses processus enfants (WebView2
compris) pendant la durée demandée. Pendant ce temps, joue le parcours à vérifier dans la fenêtre : frappe, pages,
mise au premier plan. À la fin, il ferme l'appli par --quitter, arrête ce qui resterait de l'arbre qu'il a lancé et
retire le profil jetable.

Il rend une ligne par destination hors de la machine (processus, adresse, port, premier relevé). La boucle locale
(127.0.0.0/8, ::1) n'est pas comptée.

Limites : c'est un échantillonnage, pas une écoute : une connexion qui s'ouvre et se ferme entre deux relevés échappe
(fermée, elle n'a plus de processus). « Aucune vue » ne prouve donc pas « aucune ». Un relevé ne lit pas le contenu ;
UDP (dont QUIC) n'a pas d'adresse distante lisible sans les droits administrateur : le script dit seulement si
l'arbre a ouvert des ports UDP. Une appli élevée en permanence se relève depuis une console administrateur.

    .\tools\connexions.ps1                                      l'exe de .work\sortie, 30 secondes
    .\tools\connexions.ps1 -Secondes 60 -Noms                   plus long, avec le nom inverse de chaque adresse
    .\tools\connexions.ps1 -Exe .\Aria-Essai.exe -Echouer       termine en erreur s'il y a une connexion (recette, CI)
#>
[CmdletBinding()]
param(
    # L'exe à relever. Sans lui, le seul exe de .work\sortie du dépôt (celui de build.ps1).
    [ValidateScript({ Test-Path -LiteralPath $_ -PathType Leaf })]
    [string]$Exe,
    # Durée du relevé, en secondes.
    [ValidateRange(5, 600)]
    [int]$Secondes = 30,
    # Pause entre deux relevés, en millisecondes ; le relevé lui-même en ajoute quelques dizaines.
    [ValidateRange(10, 5000)]
    [int]$Intervalle = 50,
    # Cherche le nom inverse (DNS) de chaque adresse relevée : une requête DNS par adresse.
    [switch]$Noms,
    # Garde le profil jetable à la fin (pour lire le journal de l'appli).
    [switch]$GarderProfil,
    # Termine en erreur (code 1) si une connexion hors de la machine a été relevée.
    [switch]$Echouer
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not $Exe) {
    $sortie = Join-Path (Split-Path -Parent $PSScriptRoot) '.work\sortie'
    $trouves = @(Get-ChildItem -LiteralPath $sortie -Filter '*.exe' -File -ErrorAction SilentlyContinue)
    if ($trouves.Count -ne 1) {
        throw "Aucun exe unique dans $sortie : lance d'abord .\build.ps1, ou donne -Exe."
    }
    $Exe = $trouves[0].FullName
}
$Exe = (Resolve-Path -LiteralPath $Exe).Path

# Vrai pour une adresse de la machine elle-même, qui ne sort pas.
function Test-AdresseLocale([string]$adresse) {
    return $adresse -eq '::1' -or $adresse -eq '0.0.0.0' -or $adresse -eq '::' -or $adresse.StartsWith('127.')
}

# Les identifiants de l'arbre de processus parti de $racine (lui compris).
function Get-ArbreProcessus([int]$racine) {
    $tous = @(Get-CimInstance -ClassName Win32_Process -Property ProcessId, ParentProcessId, Name)
    $arbre = @{ $racine = $true }
    $ajoute = $true
    while ($ajoute) {
        $ajoute = $false
        foreach ($p in $tous) {
            if ($arbre.ContainsKey([int]$p.ParentProcessId) -and -not $arbre.ContainsKey([int]$p.ProcessId)) {
                $arbre[[int]$p.ProcessId] = $true
                $ajoute = $true
            }
        }
    }
    $noms = @{}
    foreach ($p in $tous) {
        if ($arbre.ContainsKey([int]$p.ProcessId)) { $noms[[int]$p.ProcessId] = $p.Name }
    }
    return $noms
}

# Les connexions TCP et leur processus. Par netstat, et non Get-NetTCPConnection, dix fois plus lent : un relevé rare
# manque les connexions brèves. L'en-tête de netstat est traduit, ses lignes TCP non.
function Get-ConnexionTcp {
    foreach ($protocole in 'tcp', 'tcpv6') {
        foreach ($ligne in @(& netstat.exe -ano -p $protocole)) {
            if ($ligne -notmatch '^\s*TCP\s+\S+\s+(\S+)\s+(\S+)\s+(\d+)\s*$') { continue }
            $distant = $Matches[1]
            $etat = $Matches[2]
            $id = [int]$Matches[3]
            $coupe = $distant.LastIndexOf(':')
            [pscustomobject]@{
                Adresse = $distant.Substring(0, $coupe).Trim('[', ']')
                Port    = [int]$distant.Substring($coupe + 1)
                Etat    = $etat
                Id      = $id
            }
        }
    }
}

$profil = Join-Path ([System.IO.Path]::GetTempPath()) ("aria-connexions-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
$null = New-Item -ItemType Directory -Path $profil

$info = New-Object System.Diagnostics.ProcessStartInfo
$info.FileName = $Exe
$info.WorkingDirectory = Split-Path -Parent $Exe
$info.UseShellExecute = $false
$info.EnvironmentVariables['USERPROFILE'] = $profil

$releves = [ordered]@{}
$portsUdp = @{}
$processus = $null
try {
    try {
        $processus = [System.Diagnostics.Process]::Start($info)
    } catch [System.ComponentModel.Win32Exception] {
        if ($_.Exception.NativeErrorCode -eq 740) {
            throw "L'appli demande les droits administrateur : relance ce script depuis une console administrateur."
        }
        throw
    }
    Write-Host "Relevé de $(Split-Path -Leaf $Exe) pendant $Secondes s (profil jetable : $profil)."
    Write-Host 'Joue le parcours à vérifier dans la fenêtre pendant ce temps.'

    $debut = Get-Date
    $fin = $debut.AddSeconds($Secondes)
    $arbre = @{}
    # Les processus vus hors de l'arbre de l'appli.
    $ailleurs = @{}
    $prochainUdp = $debut.AddSeconds(1)
    $tours = 0
    while ((Get-Date) -lt $fin) {
        if ($processus.HasExited -and ((Get-Date) - $debut).TotalSeconds -lt 5) {
            throw "L'exe s'est fermé tout de suite (code $($processus.ExitCode)) : une instance déjà ouverte, ou un lancement refusé (exe dans %TEMP%, par exemple). Relance avec -GarderProfil et lis le journal de l'appli."
        }
        $tours++
        $connexions = @(Get-ConnexionTcp)
        # La liste des processus se relit lentement : seulement quand un processus encore inconnu ouvre une connexion,
        # pour ne pas laisser de trou dans le relevé.
        $inconnus = @($connexions | Where-Object { $_.Id -ne 0 -and -not $arbre.ContainsKey($_.Id) -and -not $ailleurs.ContainsKey($_.Id) })
        if ($inconnus.Count -gt 0) {
            $arbre = Get-ArbreProcessus $processus.Id
            foreach ($c in $inconnus) {
                if (-not $arbre.ContainsKey($c.Id)) { $ailleurs[$c.Id] = $true }
            }
        }
        # Les ports UDP restent ouverts : une lecture toutes les cinq secondes suffit, avec l'arbre à jour.
        if ((Get-Date) -ge $prochainUdp) {
            $arbre = Get-ArbreProcessus $processus.Id
            foreach ($u in @(Get-NetUDPEndpoint -ErrorAction SilentlyContinue)) {
                $id = [int]$u.OwningProcess
                if ($arbre.ContainsKey($id) -and -not (Test-AdresseLocale $u.LocalAddress)) {
                    $portsUdp["$($arbre[$id])|$($u.LocalPort)"] = $true
                }
            }
            $prochainUdp = (Get-Date).AddSeconds(5)
        }
        foreach ($c in $connexions) {
            $id = $c.Id
            # Port 0 : une écoute, sans destination.
            if ($c.Port -eq 0 -or -not $arbre.ContainsKey($id) -or (Test-AdresseLocale $c.Adresse)) { continue }
            $cle = "$($arbre[$id])|$($c.Adresse)|$($c.Port)"
            if (-not $releves.Contains($cle)) {
                $releves[$cle] = [pscustomobject]@{
                    Processus = $arbre[$id]
                    Adresse   = $c.Adresse
                    Port      = $c.Port
                    Etat      = $c.Etat
                    Seconde   = [math]::Round(((Get-Date) - $debut).TotalSeconds, 1)
                    Nom       = ''
                }
            }
        }
        Start-Sleep -Milliseconds $Intervalle
    }
} finally {
    if ($null -ne $processus -and -not $processus.HasExited) {
        # Fermeture propre par --quitter, avec le même profil, puis arrêt de ce qui resterait de l'arbre lancé ici.
        $info.Arguments = '--quitter'
        try {
            $quitter = [System.Diagnostics.Process]::Start($info)
            $null = $quitter.WaitForExit(15000)
        } catch {
            Write-Warning "--quitter n'a pas pu être lancé : $($_.Exception.Message)"
        }
        $null = $processus.WaitForExit(15000)
        $restants = Get-ArbreProcessus $processus.Id
        foreach ($id in $restants.Keys) {
            Stop-Process -Id $id -Force -ErrorAction SilentlyContinue
        }
    }
    if ($GarderProfil) {
        Write-Host "Profil gardé : $profil"
    } else {
        Start-Sleep -Milliseconds 500
        Remove-Item -LiteralPath $profil -Recurse -Force -ErrorAction SilentlyContinue
        if (Test-Path -LiteralPath $profil) { Write-Warning "Profil jetable non retiré (fichier encore ouvert) : $profil" }
    }
}

$liste = @($releves.Values)
if ($Noms) {
    foreach ($r in $liste) {
        try {
            $r.Nom = (Resolve-DnsName -Name $r.Adresse -Type PTR -DnsOnly -ErrorAction Stop | Select-Object -First 1).NameHost
        } catch {
            $r.Nom = '(pas de nom inverse)'
        }
    }
}

Write-Host ''
$ecart = [math]::Round(((Get-Date) - $debut).TotalMilliseconds / [math]::Max($tours, 1))
Write-Host "Échantillonnage : $tours relevés, un toutes les $ecart ms environ. Une connexion plus brève peut échapper."
if ($liste.Count -eq 0) {
    Write-Host 'Aucune connexion TCP hors de la machine vue.'
} else {
    Write-Host "$($liste.Count) destination(s) TCP hors de la machine :"
}
if ($portsUdp.Count -gt 0) {
    $udp = ($portsUdp.Keys | ForEach-Object { $_ -replace '\|', ' port ' }) -join ', '
    Write-Host "Ports UDP ouverts par l'arbre (destinations illisibles sans les droits administrateur) : $udp"
}
$liste
if ($Echouer -and $liste.Count -gt 0) { exit 1 }
