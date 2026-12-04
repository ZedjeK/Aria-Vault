<#
.SYNOPSIS
Vérifie que le zip de la version embarque bien le Vaultwarden préparé par tools\vaultwarden.ps1.

.DESCRIPTION
Contrôles, sur le zip fait par tools\empaqueter.ps1 :
  - le zip est à plat (aucune entrée avec un chemin) : l'installeur de la 0.8.x ne lit pas autre chose ;
  - il contient Aria-Vault.exe, fichiers.txt, BUILDINFO.txt et les deux textes de licence de Vaultwarden et de son
    interface web, et fichiers.txt les liste tous ;
  - l'exe est assez gros pour contenir Vaultwarden et son interface web ;
  - l'exe, lancé avec --versions-embarquees, dit ce qu'il embarque, et les empreintes SHA-256 qu'il recalcule sur ses
    propres octets sont celles de embarque.json (la préparation) et celle de l'épingle pour l'interface web ;
  - l'exe, lancé avec --extraire-moteur dans un dossier neuf, sort Vaultwarden et son interface web : l'empreinte de
    vaultwarden.exe est celle de embarque.json, web-vault\index.html existe et la version de l'interface web est celle
    de l'épingle ;
  - avec -DemarrerMoteur, l'exe, lancé avec --essayer-moteur, démarre le vrai Vaultwarden sur un port libre avec un
    coffre neuf, le voit répondre, l'arrête et libère le port ;
  - l'exe, lancé avec --essayer-reprise sur un dossier de la 0.8.x fabriqué (jeton chiffré par DPAPI sans entropie,
    comme la 0.8.x), le reprend : le jeton est relu avec la protection du socle, les réglages sont écrits,
    config.json et le coffre n'ont pas bougé, le coffre est copié à part, et le jeton n'est en clair dans aucun
    fichier ;
  - l'archive des sources de Vaultwarden (AGPL-3.0), si elle est à côté du zip, a l'empreinte de embarque.json.

Avec -Empreintes <fichier>, et si tous les contrôles passent, écrit le bloc « Empreintes SHA-256 » des notes de la
release : celle du zip, celle de l'exe (que la mise à jour de la 0.8.x lit dans les notes) et celle des sources de
Vaultwarden, qui doivent alors être à côté du zip.

Code de retour non nul au premier contrôle qui échoue. Ne lance l'exe que pour ses diagnostics, sans fenêtre (et, avec -DemarrerMoteur, le Vaultwarden qu'il embarque).

    .\tools\verifier-vaultwarden.ps1
    .\tools\verifier-vaultwarden.ps1 -Zip .work\release\Aria-Vault-0.9.0.zip -Vaultwarden .work\vaultwarden

.PARAMETER Zip
Le zip à vérifier. Défaut : .work\release\Aria-Vault-<version>.zip, la version venant de tools\version.ps1.

.PARAMETER Vaultwarden
Le dossier de tools\vaultwarden.ps1. Défaut : .work\vaultwarden.

.PARAMETER Empreintes
Le fichier où écrire le bloc d'empreintes des notes de la release (Markdown). Sans lui, rien n'est écrit.

.PARAMETER DemarrerMoteur
Lance aussi, pour de bon, le Vaultwarden de l'exe : `Aria-Vault.exe --essayer-moteur` le sort dans un dossier neuf, le démarre sur un port libre avec un coffre neuf, attend sa réponse puis l'arrête. À réserver à un exe qui embarque le vrai Vaultwarden (la release) : avec un moteur factice, ce contrôle échoue.
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$Zip = '',
    [string]$Vaultwarden = '',
    [string]$Empreintes = '',
    [switch]$DemarrerMoteur
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$racine = Split-Path -Parent $PSScriptRoot
if (-not $Zip) {
    $version = "$(& (Join-Path $PSScriptRoot 'version.ps1') | Select-Object -Last 1)".Trim()
    $Zip = Join-Path $racine ".work\release\Aria-Vault-$version.zip"
}
if (-not $Vaultwarden) { $Vaultwarden = Join-Path $racine '.work\vaultwarden' }

$echecs = New-Object Collections.Generic.List[string]
function Controler([string]$quoi, [bool]$ok, [string]$detail = '') {
    if ($ok) { Write-Host "  ok   $quoi" }
    else {
        Write-Host "  ECHEC $quoi $detail" -ForegroundColor Red
        $script:echecs.Add($quoi)
    }
}

foreach ($chemin in $Zip, (Join-Path $Vaultwarden 'embarque.json')) {
    if (-not (Test-Path -LiteralPath $chemin -PathType Leaf)) { throw "$chemin est introuvable." }
}
$releve = Get-Content -LiteralPath (Join-Path $Vaultwarden 'embarque.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$epingle = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'vaultwarden.json') -Raw -Encoding UTF8 | ConvertFrom-Json

$empreinteExe = ''
$empreinteSources = ''

Write-Host "Zip : $Zip"
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Zip).Path)
try {
    $noms = @($archive.Entries | ForEach-Object { $_.FullName })
    $avecChemin = @($noms | Where-Object { $_ -match '[\\/:]' })
    Controler 'le zip est à plat (aucune entrée avec un chemin)' ($avecChemin.Count -eq 0) ($avecChemin -join ', ')

    foreach ($nom in 'Aria-Vault.exe', 'fichiers.txt', 'BUILDINFO.txt', 'LICENCE-Vaultwarden-AGPL-3.0.txt', 'LICENCE-interface-web-GPL-3.0.txt') {
        Controler "$nom est dans le zip" ($noms -contains $nom)
    }
    $entreeListe = $archive.Entries | Where-Object { $_.FullName -eq 'fichiers.txt' } | Select-Object -First 1
    if ($entreeListe) {
        $lecteur = New-Object IO.StreamReader($entreeListe.Open(), [Text.Encoding]::UTF8)
        try { $listes = @($lecteur.ReadToEnd() -split "`r?`n" | Where-Object { $_ }) } finally { $lecteur.Dispose() }
        $absents = @($noms | Where-Object { $_ -ne 'fichiers.txt' -and $listes -notcontains $_ })
        Controler 'fichiers.txt liste tous les fichiers du zip' ($absents.Count -eq 0) ($absents -join ', ')
    }

    $entreeExe = $archive.Entries | Where-Object { $_.FullName -eq 'Aria-Vault.exe' } | Select-Object -First 1
    if (-not $entreeExe) {
        # Un résultat de vérification, pas une erreur d'usage : le constat est déjà affiché, le code de retour dit le reste.
        Write-Host "Échec : Aria-Vault.exe est absent du zip, rien à vérifier de plus ($($echecs.Count) contrôle(s) en échec)." -ForegroundColor Red
        exit 1
    }

    # L'exe, sorti du zip dans un dossier neuf, pour être lancé tel qu'il est livré.
    $dossier = Join-Path ([IO.Path]::GetTempPath()) ("aria-vault-verif-" + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $dossier | Out-Null
    try {
        $exe = Join-Path $dossier 'Aria-Vault.exe'
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entreeExe, $exe)
        $empreinteExe = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()

        $minimum = (Get-Item -LiteralPath (Join-Path $Vaultwarden 'vaultwarden.exe.gz')).Length +
            (Get-Item -LiteralPath (Join-Path $Vaultwarden 'web-vault.tar.gz')).Length
        $taille = (Get-Item -LiteralPath $exe).Length
        Controler "l'exe contient Vaultwarden ($([math]::Round($taille / 1MB, 1)) Mo, au moins $([math]::Round($minimum / 1MB, 1)) Mo)" ($taille -gt $minimum)

        $fichierReleve = Join-Path $dossier 'releve.json'
        $processus = Start-Process -FilePath $exe -ArgumentList '--versions-embarquees', "`"$fichierReleve`"" -PassThru -WindowStyle Hidden
        $fini = $processus.WaitForExit(120000)
        if (-not $fini) {
            try { $processus.Kill() } catch { Write-Verbose "L'exe est déjà arrêté : $($_.Exception.Message)" }
            Controler "l'exe répond à --versions-embarquees en moins de 2 minutes" $false
        }
        else {
            Controler "l'exe répond à --versions-embarquees (code de sortie $($processus.ExitCode))" ($processus.ExitCode -eq 0)
            if ($processus.ExitCode -eq 0 -and (Test-Path -LiteralPath $fichierReleve -PathType Leaf)) {
                $dit = Get-Content -LiteralPath $fichierReleve -Raw -Encoding UTF8 | ConvertFrom-Json
                Controler 'l''exe dit qu''il embarque Vaultwarden' ([bool]$dit.embarque)
                Controler 'empreinte du moteur : celle de la préparation' ($dit.moteur.sha256 -eq $releve.vaultwarden.sha256Gz) "(exe $($dit.moteur.sha256), préparation $($releve.vaultwarden.sha256Gz))"
                Controler "empreinte de l'interface web : celle de la préparation" ($dit.interfaceWeb.sha256 -eq $releve.interfaceWeb.sha256) "(exe $($dit.interfaceWeb.sha256), préparation $($releve.interfaceWeb.sha256))"
                Controler "empreinte de l'interface web : celle de l'épingle" ($dit.interfaceWeb.sha256 -eq $epingle.webVault.sha256)
                Controler 'version de Vaultwarden : celle de l''épingle' ($dit.preparation.vaultwarden.version -eq $epingle.vaultwarden.version -and $dit.preparation.vaultwarden.commit -eq $epingle.vaultwarden.commit)
            }
            else { Controler "le diagnostic de l'exe a écrit son relevé" $false }
        }

        # Le moteur, sorti de l'exe dans un dossier neuf : l'exe doit savoir le sortir, et ce qui sort doit être ce que
        # la préparation a produit.
        $dossierMoteur = Join-Path $dossier 'moteur'
        $processus = Start-Process -FilePath $exe -ArgumentList '--extraire-moteur', "`"$dossierMoteur`"" -PassThru -WindowStyle Hidden
        $fini = $processus.WaitForExit(120000)
        if (-not $fini) {
            try { $processus.Kill() } catch { Write-Verbose "L'exe est déjà arrêté : $($_.Exception.Message)" }
            Controler "l'exe sort son moteur (--extraire-moteur) en moins de 2 minutes" $false
        }
        else {
            Controler "l'exe sort son moteur (--extraire-moteur, code de sortie $($processus.ExitCode))" ($processus.ExitCode -eq 0)
            if ($processus.ExitCode -eq 0) {
                $moteurSorti = Join-Path $dossierMoteur 'vaultwarden.exe'
                $empreinteSortie = ''
                if (Test-Path -LiteralPath $moteurSorti -PathType Leaf) { $empreinteSortie = (Get-FileHash -LiteralPath $moteurSorti -Algorithm SHA256).Hash.ToLowerInvariant() }
                Controler 'le moteur sorti a l''empreinte de la préparation' ($empreinteSortie -eq $releve.vaultwarden.sha256Exe) "(sorti $empreinteSortie, préparation $($releve.vaultwarden.sha256Exe))"
                Controler "l'interface web sortie a un index.html" (Test-Path -LiteralPath (Join-Path $dossierMoteur 'web-vault\index.html') -PathType Leaf)
                $fichierNote = Join-Path $dossierMoteur 'extraction.json'
                if (Test-Path -LiteralPath $fichierNote -PathType Leaf) {
                    $note = Get-Content -LiteralPath $fichierNote -Raw -Encoding UTF8 | ConvertFrom-Json
                    Controler "version de l'interface web sortie : celle de l'épingle" ("v$($note.interfaceWeb.version)" -eq $epingle.webVault.version) "(sortie $($note.interfaceWeb.version), épingle $($epingle.webVault.version))"
                }
                else { Controler "l'exe a écrit extraction.json" $false }
            }
        }

        # Le vrai Vaultwarden, lancé par l'exe : il démarre, répond, s'arrête, le port est libéré.
        if ($DemarrerMoteur) {
            $dossierEssai = Join-Path $dossier 'essai'
            $processus = Start-Process -FilePath $exe -ArgumentList '--essayer-moteur', "`"$dossierEssai`"" -PassThru -WindowStyle Hidden
            $fini = $processus.WaitForExit(240000)
            if (-not $fini) {
                try { $processus.Kill() } catch { Write-Verbose "L'exe est déjà arrêté : $($_.Exception.Message)" }
                Controler "l'exe démarre Vaultwarden (--essayer-moteur) en moins de 4 minutes" $false
            }
            else {
                $fichierEssai = Join-Path $dossierEssai 'essai.json'
                $essai = $null
                if (Test-Path -LiteralPath $fichierEssai -PathType Leaf) { $essai = Get-Content -LiteralPath $fichierEssai -Raw -Encoding UTF8 | ConvertFrom-Json }
                Controler "l'exe démarre Vaultwarden (--essayer-moteur, code de sortie $($processus.ExitCode))" ($processus.ExitCode -eq 0) $(if ($essai -and $essai.erreur) { "(" + $essai.erreur + ")" } else { '' })
                if ($essai) {
                    foreach ($ligne in $essai.journal) { Write-Host "       $ligne" }
                    Controler 'Vaultwarden a répondu à /alive puis a été arrêté' ([bool]$essai.ok -and [bool]$essai.arrete)
                    Controler 'le port local est libre après l''arrêt' ([bool]$essai.portLibereALArret)
                    Controler 'Vaultwarden a été rattaché à l''exe (il ne survit pas à un plantage)' ([bool]$essai.rattache)
                }
                else { Controler "l'exe a écrit essai.json" $false }
            }
        }
        # La reprise des données de la 0.8.x, jouée par l'exe sur un dossier fabriqué : le jeton y est chiffré comme la
        # 0.8.x le faisait (DPAPI sans entropie). L'exe doit le relire, le ranger avec la protection du socle, ne rien
        # changer à config.json ni à data\, copier le coffre à part, et ne laisser le jeton en clair nulle part.
        Add-Type -AssemblyName System.Security
        $dossierReprise = Join-Path $dossier 'reprise\.Aria-Vault'
        New-Item -ItemType Directory -Path (Join-Path $dossierReprise 'data') -Force | Out-Null
        $jetonEssai = 'jeton-d-essai-' + [Guid]::NewGuid().ToString('N')
        $blocEssai = [Security.Cryptography.ProtectedData]::Protect([Text.Encoding]::UTF8.GetBytes($jetonEssai), $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
        $configEssai = [ordered]@{ domaine = 'coffre.exemple.org'; jetonDuckDNS = [Convert]::ToBase64String($blocEssai); inscriptions = $false }
        $utf8SansBom = New-Object Text.UTF8Encoding($false)
        [IO.File]::WriteAllText((Join-Path $dossierReprise 'config.json'), ($configEssai | ConvertTo-Json), $utf8SansBom)
        [IO.File]::WriteAllText((Join-Path $dossierReprise 'data\db.sqlite3'), 'base d''essai', $utf8SansBom)
        $avantConfig = (Get-FileHash -LiteralPath (Join-Path $dossierReprise 'config.json') -Algorithm SHA256).Hash
        $avantBase = (Get-FileHash -LiteralPath (Join-Path $dossierReprise 'data\db.sqlite3') -Algorithm SHA256).Hash
        $fichierReprise = Join-Path $dossier 'rapport-reprise.json'
        $processus = Start-Process -FilePath $exe -ArgumentList '--essayer-reprise', "`"$dossierReprise`"", "`"$fichierReprise`"" -PassThru -WindowStyle Hidden
        $fini = $processus.WaitForExit(120000)
        if (-not $fini) {
            try { $processus.Kill() } catch { Write-Verbose "L'exe est déjà arrêté : $($_.Exception.Message)" }
            Controler "l'exe reprend les données de la 0.8.x (--essayer-reprise) en moins de 2 minutes" $false
        }
        else {
            $rapport = $null
            if (Test-Path -LiteralPath $fichierReprise -PathType Leaf) { $rapport = Get-Content -LiteralPath $fichierReprise -Raw -Encoding UTF8 | ConvertFrom-Json }
            Controler "l'exe reprend les données de la 0.8.x (--essayer-reprise, code de sortie $($processus.ExitCode))" ($processus.ExitCode -eq 0) $(if ($rapport -and $rapport.erreur) { "(" + $rapport.erreur + ")" } else { '' })
            if ($rapport -and $rapport.ok) {
                Controler 'la reprise n''a rien laissé de côté' (@($rapport.bilan.nonRepris).Count -eq 0) ($rapport.bilan.nonRepris -join ' | ')
                Controler 'le jeton chiffré à l''ancienne est relu avec la protection du socle' ([bool]$rapport.secretsLisibles.'dns-identifiants')
                Controler 'les réglages de l''appli sont écrits' ([bool]$rapport.reglagesAppliPresents)
                Controler 'config.json et le coffre n''ont pas bougé' (((Get-FileHash -LiteralPath (Join-Path $dossierReprise 'config.json') -Algorithm SHA256).Hash -eq $avantConfig) -and ((Get-FileHash -LiteralPath (Join-Path $dossierReprise 'data\db.sqlite3') -Algorithm SHA256).Hash -eq $avantBase))
                $copies = @(Get-ChildItem -LiteralPath (Join-Path $dossierReprise 'sauvegardes') -Directory -Filter 'reprise-*' -ErrorAction SilentlyContinue)
                $copieBase = ''
                if ($copies.Count -eq 1) { $copieBase = Join-Path $copies[0].FullName 'data\db.sqlite3' }
                Controler 'le coffre est copié à part avant toute écriture' ($copieBase -and (Test-Path -LiteralPath $copieBase -PathType Leaf) -and ((Get-FileHash -LiteralPath $copieBase -Algorithm SHA256).Hash -eq $avantBase))
                $enClair = @(Get-ChildItem -LiteralPath $dossierReprise -Recurse -File | Where-Object { [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($_.FullName)).Contains($jetonEssai) })
                Controler 'le jeton n''est en clair dans aucun fichier' ($enClair.Count -eq 0) (($enClair | ForEach-Object { $_.Name }) -join ', ')
            }
            else { Controler "l'exe a écrit un rapport de reprise réussi" $false }
        }
    }
    finally { Remove-Item -LiteralPath $dossier -Recurse -Force -ErrorAction SilentlyContinue }
}
finally { $archive.Dispose() }

# Les sources exactes (AGPL-3.0), jointes à la release à côté du zip : seulement si elles y sont.
$sources = Join-Path (Split-Path -Parent (Resolve-Path -LiteralPath $Zip).Path) $releve.sources.nom
if (Test-Path -LiteralPath $sources -PathType Leaf) {
    $empreinteSources = (Get-FileHash -LiteralPath $sources -Algorithm SHA256).Hash.ToLowerInvariant()
    Controler "l'archive des sources de Vaultwarden a l'empreinte de la préparation" ($empreinteSources -eq $releve.sources.sha256)
}
elseif ($Empreintes) { Controler "les sources $($releve.sources.nom) sont à côté du zip" $false }
else { Write-Host "  (les sources $($releve.sources.nom) ne sont pas à côté du zip : non contrôlées)" }

if ($echecs.Count -gt 0) {
    Write-Host "Échec : $($echecs.Count) contrôle(s)." -ForegroundColor Red
    exit 1
}
if ($Empreintes) {
    # Le bloc des notes : une ligne « empreinte  nom » par fichier, comme sha256sum. La mise à jour de la 0.8.x cherche
    # celle de « Aria-Vault.exe » et celle du zip ; les sources de Vaultwarden (AGPL-3.0) y sont aussi.
    $empreinteZip = (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLowerInvariant()
    $bloc = @(
        '## Empreintes SHA-256',
        '',
        '```text',
        "$empreinteZip  $(Split-Path -Leaf $Zip)",
        "$empreinteExe  Aria-Vault.exe (dans le zip)",
        "$empreinteSources  $($releve.sources.nom)",
        '```'
    )
    [IO.File]::WriteAllText($Empreintes, (($bloc -join "`n") + "`n"), (New-Object Text.UTF8Encoding($false)))
    Write-Host "Empreintes écrites dans $Empreintes"
}
Write-Host 'Tous les contrôles passent.' -ForegroundColor Cyan
exit 0
