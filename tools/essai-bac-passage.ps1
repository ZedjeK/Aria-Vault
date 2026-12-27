<#
.SYNOPSIS
Joue le cycle d'une appli dans Windows Sandbox : installation, pages, réglage, mise à jour, désinstallation.

.DESCRIPTION
Fichier du socle commun : le même dans toutes les applis et dans le dépôt modèle. Il ne se lance pas à la main :
essai-bac.ps1 le copie, le rejoue à blanc sur le poste, puis le lance dans le bac.

Il lit passage.json et les zips dans son propre dossier, monté en lecture seule, et écrit ses preuves dans -Resultats :
resultats.txt (une ligne par contrôle), photos, textes lus, journaux de l'appli. Dans le bac, il change le registre,
installe et désinstalle l'appli. Hors du bac, il refuse de partir sans -Montrer, qui neutralise tous ses gestes.

Le cycle commun, dans l'ordre :

- aperçu du zip, installation refusée, raccourci étranger laissé ;
- installation, assistant, chaque page photographiée en grand et en 900 × 600, réglage retrouvé après réouverture,
  dialogue au clavier ;
- désinstallation avec les données, rien ne reste ;
- version d'avant installée puis mise à jour (ou nouvelle installation, sans version d'avant), désinstallation sans les
  données, qui restent.

Ce qui est propre à l'appli vit dans son fichier tools\essai-bac-appli.ps1, chargé après les gestes communs. Il peut
définir, au choix :

    function Scenario-Appli { … }        appli neuve, ouverte, menu lu
    function Scenario-Ancienne { … }     version d'avant ouverte : y mettre des données
    function Scenario-MiseAJour { … }    après la mise à jour : les retrouver
    $boutonAssistant = '^Plus tard$'     si l'assistant de l'appli ne se ferme pas par « Passer »
    $assistantRevient = $true            s'il peut revenir à chaque ouverture : le kit le referme, sans compter un échec
    $tracesAdmises = 'expression'        ce que l'appli annonce laisser hors de son dossier

À blanc, ce fichier tourne sur le poste : tout geste qui n'est pas de essai-bac-outils.ps1 y passe derrière
« if (-not $Montrer) { … } ».
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    # Où écrire les preuves.
    [string]$Resultats = 'C:\essai\resultats',
    # Le WebView2 de l'hôte : le bac n'en a pas.
    [string]$Moteur = 'C:\essai\webview2',
    # Essai à blanc : rien n'est lancé ni changé hors du dossier de résultats.
    [switch]$Montrer
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$dansLeBac = $env:USERNAME -eq 'WDAGUtilityAccount'
if (-not $dansLeBac -and -not $Montrer) { throw 'Ce script installe et désinstalle : hors de Windows Sandbox, seulement avec -Montrer.' }

$null = New-Item -ItemType Directory -Path $Resultats -Force
$bilan = Join-Path $Resultats 'resultats.txt'
$transcrit = $false
try {
    $entree = $PSScriptRoot
    $passage = [IO.File]::ReadAllText((Join-Path $entree 'passage.json'), [Text.Encoding]::UTF8) | ConvertFrom-Json
    $nomExe = [string]$passage.nom
    $elevee = [bool]$passage.elevee
    $etapesVoulues = @($passage.etapes | Where-Object { $_ })
    $boutonAssistant = '^Passer$'
    $assistantRevient = $false
    $tracesAdmises = '^$'

    # À blanc, un faux poste dans les résultats : un geste oublié n'atteindrait pas le vrai.
    $profilUtilisateur = $env:USERPROFILE
    $bureau = [Environment]::GetFolderPath('Desktop')
    $programmes = $env:ProgramFiles
    if ($Montrer) {
        $faux = Join-Path $Resultats 'faux-poste'
        $profilUtilisateur = Join-Path $faux 'profil'
        $bureau = Join-Path $faux 'Bureau'
        $programmes = Join-Path $faux 'Program Files'
        $null = New-Item -ItemType Directory -Path $profilUtilisateur, $bureau, $programmes -Force
    }
    $travail = Join-Path $profilUtilisateur 'Downloads\essai'
    $donnees = Join-Path $profilUtilisateur ".$nomExe"
    # Une appli élevée en permanence vit dans Program Files, les autres dans leur dossier de données (décision 0017).
    $programme = if ($elevee) { Join-Path $programmes $nomExe } else { Join-Path $donnees 'programme' }
    $exeInstalle = Join-Path $programme "$nomExe.exe"
    $lien = Join-Path $bureau "$($nomExe -replace '-', ' ').lnk"
    $temoinFamille = Join-Path $profilUtilisateur '.Aria\temoin.txt'

    . (Join-Path $entree 'essai-bac-outils.ps1')
    $scenario = Join-Path $entree 'essai-bac-appli.ps1'
    if (Test-Path -LiteralPath $scenario) { . $scenario }

    # Un transcript à part : y écrire aussi le bilan arrêterait le script.
    $null = Start-Transcript -Path (Join-Path $Resultats 'transcript.txt') -Force
    $transcrit = $true
    if ($etapesVoulues.Count -gt 0) { Noter "seules étapes demandées, avec celles dont la suite dépend : $($etapesVoulues -join ', ')" }
    $versionMoteur = (Get-Item -LiteralPath (Join-Path $Moteur 'msedgewebview2.exe')).VersionInfo.FileVersion

    # Décompresse un zip livré, après avoir vérifié son empreinte ; rend le chemin de l'exe.
    function Deballer([string]$nom, [string]$dossier) {
        $zip = Join-Path $entree $nom
        if (Test-Path -LiteralPath "$zip.sha256") {
            $attendue = ([IO.File]::ReadAllText("$zip.sha256") -split '\s+')[0]
            Exiger ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -eq $attendue) "$nom : empreinte égale à son .sha256"
        }
        else { Noter "$nom : aucun .sha256 joint, empreinte non vérifiée" }
        $cible = Join-Path $travail $dossier
        Expand-Archive -LiteralPath $zip -DestinationPath $cible -Force
        $exe = @(Get-ChildItem -LiteralPath $cible -Recurse -File -Filter "$nomExe.exe")
        if ($exe.Count -ne 1) { throw "$nom contient $($exe.Count) fichier(s) $nomExe.exe, un seul attendu" }
        return $exe[0].FullName
    }
    function Jouer-Scenario([string]$nom) {
        if (Get-Command $nom -CommandType Function -ErrorAction SilentlyContinue) { & $nom }
        else { Noter "l'appli n'a pas de $nom" }
    }
    # Un réglage que toute appli du socle a : la vitesse du fond animé.
    function Regler-Vitesse {
        $null = Aller 'Paramètres'
        $null = Basculer '^Rapide'
        Verifier (Attendre { (Lire-Reglage) -match '"vitesse"\s*:\s*"rapide"' }) 'la vitesse « Rapide » est enregistrée'
    }

    Etape 'Préparation du bac' -Vitale {
        $v = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
        $lua = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System').EnableLUA
        Noter "Windows build $($v.CurrentBuild).$($v.UBR), EnableLUA $lua, écran $([Windows.Forms.Screen]::PrimaryScreen.Bounds.Size), échelle $echelle"
        $ci = 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy'
        $sac = Get-ItemProperty $ci -ErrorAction SilentlyContinue
        $etat = if ($sac -and $sac.PSObject.Properties['VerifiedAndReputablePolicyState']) { $sac.VerifiedAndReputablePolicyState } else { 'absent' }
        Noter "WebView2 de l'hôte $versionMoteur ; contrôle intelligent des applications avant : $etat"
        if (-not $Montrer) {
            # Il refuse tout exe non signé, même quand le poste l'a coupé : coupé ici, dans le bac seulement.
            Set-ItemProperty $ci VerifiedAndReputablePolicyState 0 -Type DWord
            $null = '' | CiTool.exe --refresh --json
            # Les trois valeurs vont ensemble : une appli élevée ignore la variable d'environnement de WebView2.
            $edge = 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate'; $guid = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
            foreach ($x in @(
                    @('HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\BrowserExecutableFolder', '*', $Moteur),
                    @("$edge\ClientState\$guid", 'EBWebView', $Moteur),
                    @("$edge\Clients\$guid", 'pv', $versionMoteur))) {
                if (-not (Test-Path -LiteralPath $x[0])) { $null = New-Item -Path $x[0] -Force }
                $null = New-ItemProperty -LiteralPath $x[0] -Name $x[1] -Value $x[2] -PropertyType String -Force
            }
        }
        $script:exe = Deballer $passage.zip 'neuve'
        $script:exeAncien = if ($passage.zipAncien) { Deballer $passage.zipAncien 'ancienne' } else { '' }
        $dossier = Split-Path -Parent $exe
        $annonces = @([IO.File]::ReadAllLines((Join-Path $dossier 'fichiers.txt')) | Where-Object { $_.Trim() })
        $manquants = @($annonces | Where-Object { -not (Test-Path -LiteralPath (Join-Path $dossier $_)) })
        Verifier ($annonces.Count -gt 0 -and $manquants.Count -eq 0) 'le zip contient tous les fichiers de fichiers.txt' "$($annonces -join ', ') ; manquent : $($manquants -join ', ')"
        # Le dossier commun de la famille, qu'aucune désinstallation ne doit toucher.
        $null = New-Item -ItemType Directory -Path (Split-Path -Parent $temoinFamille) -Force
        [IO.File]::WriteAllText($temoinFamille, 'intact', $utf8)
        $script:temoins = @(Relever-Temoin)
        Noter "témoins d'avant : $($temoins.Count) lignes"
    }

    Etape 'Aperçu du zip' {
        # Ce que l'Explorateur laisse quand on ouvre l'exe depuis le zip : l'exe seul, dans Temp1_<zip>.
        $racineApercu = Join-Path $(if ($Montrer) { $travail } else { $env:TEMP }) "Temp1_$($passage.zip)"
        $apercu = Join-Path $racineApercu ([IO.Path]::GetFileNameWithoutExtension($passage.zip))
        $null = New-Item -ItemType Directory -Path $apercu -Force
        Copy-Item -LiteralPath $exe -Destination $apercu
        Lancer (Join-Path $apercu "$nomExe.exe")
        $null = Attendre { (Lire-Boite) -ne '' } 60
        $texte = Lire-Boite
        Verifier ($texte -match 'décompress') "lancé depuis l'aperçu, l'exe demande de décompresser d'abord" $texte
        Capturer '01-apercu' -Secondes 0
        Fermer-Boite
        Verifier (Sans-Processus) "il s'arrête ensuite"
        Verifier (-not (Test-Path -LiteralPath $programme)) "rien n'est installé"
        Vider-Processus
        # L'exe se libère un peu après la fin de son processus.
        for ($i = 0; $i -lt 10 -and (Test-Path -LiteralPath $racineApercu); $i++) {
            Remove-Item -LiteralPath $racineApercu -Recurse -Force -ErrorAction SilentlyContinue
            Patienter 1
        }
    }

    Etape 'Installation refusée, raccourci étranger' {
        Vider-Processus
        $dejaLa = Test-Path -LiteralPath $donnees
        $raccourciEtranger = (New-Object -ComObject WScript.Shell).CreateShortcut($lien)
        $raccourciEtranger.TargetPath = "$env:windir\System32\notepad.exe"
        $raccourciEtranger.Save()
        try {
            Lancer $exe
            Exiger (Attendre { @(Chercher-Actif '^Installer$').Count -gt 0 -or (Lire-Boite) -ne '' } 240) "l'exe du zip s'ouvre"
            Exiger ((Lire-Boite) -eq '') "il propose de s'installer" (Lire-Boite)
            $null = Garder-Texte '02-refus'
            Capturer '02-refus'
            Verifier ((Lire-Case 'raccourci') -match 'inactive') 'un raccourci du même nom qui pointe ailleurs : sa case est inactive' (Lire-Case 'raccourci')
            $null = Cliquer '^Annuler$'
            Verifier (Sans-Processus) "refusée, l'appli se ferme"
            Verifier (-not (Test-Path -LiteralPath $programme)) "rien n'est installé"
            Verifier ((Test-Path -LiteralPath $donnees) -eq $dejaLa) 'le refus ne crée pas le dossier de données'
            Verifier ((Lire-Cible $lien) -like '*notepad.exe') 'le raccourci étranger reste tel quel' (Lire-Cible $lien)
        }
        finally { Remove-Item -LiteralPath $lien -Force }
    }

    Etape 'Installation' -Vitale {
        $null = Installer-Appli $exe $passage.version '03' -Raccourci
        Verifier ((Lire-Cible $lien) -eq $exeInstalle) 'le raccourci du Bureau lance le programme installé' (Lire-Cible $lien)
        $null = Attendre { @(Chercher-Actif $boutonAssistant).Count -gt 0 } 90
        $null = Garder-Texte '03-assistant'
        Capturer '03-assistant'
        Passer-Assistant
    }

    Etape 'Pages' {
        $null = Attendre { @(Lister-Page) -contains 'Paramètres' }
        $pages = @(Lister-Page)
        Verifier ($pages.Count -gt 0 -and $pages -contains 'Paramètres') 'le menu donne ses pages' ($pages -join ', ')
        $avantLecture = ''
        foreach ($taille in @(@(1200, 800, 'grande'), @(900, 600, 'petite'))) {
            Dimensionner $taille[0] $taille[1]
            $rang = 0
            foreach ($page in $pages) {
                $rang++
                $repere = '04-{0}-{1:00}-{2}' -f $taille[2], $rang, ($page -replace '\W+', '-')
                if (-not (Cliquer "^$([regex]::Escape($page))`$" -Premier)) { continue }
                Patienter 1
                $change = Attendre { (Lire-Remplie) -and (Lire-Texte) -ne $avantLecture }
                $texte = Garder-Texte $repere
                Verifier $change "la page « $page » s'affiche ($($taille[2]) fenêtre)" "$(@($texte -split "`n").Count) textes"
                $avantLecture = $texte
                Capturer $repere -Secondes 40
            }
        }
        Dimensionner 1200 800
        Garder-Journal '04-journal'
    }

    Etape 'Réglage gardé, réouverture' {
        Regler-Vitesse
        Quitter-Appli
        $delai = Ouvrir-Appli
        Verifier (Attendre { @(Chercher-Actif '^Paramètres$').Count -gt 0 } 60) "rouverte, l'appli montre son menu" "interface montée en $delai s"
        $null = Aller 'Paramètres'
        $vitesse = Lire-Case '^Rapide'
        Verifier ($vitesse -match '^(On|True)') 'elle retrouve la vitesse' $vitesse
        # Cherché une fois la page lue : dans une fenêtre encore vide, il serait absent aussi.
        if ($assistantRevient) { Noter "l'assistant de l'appli peut revenir : son retour n'est pas jugé" }
        else { Verifier (@(Chercher $boutonAssistant).Count -eq 0) "l'assistant ne revient pas" }
    }

    Etape 'Clavier' {
        $null = Aller 'Paramètres'
        Activer-Fenetre
        $avantTab = Dire-Clavier
        $vus = New-Object Collections.Generic.List[string]
        for ($i = 0; $i -lt 12; $i++) { $f = Avancer-Focus; if ($f -and -not $vus.Contains($f)) { $vus.Add($f) } }
        Verifier ($vus.Count -ge 5) 'Tab passe d''un élément à l''autre' ($vus -join ' > ')
        if ($vus.Count -lt 5) { Garder-Clavier 'clavier-tab' $avantTab }
        $null = Cliquer '^Désinstaller$'
        Verifier (Attendre { @(Chercher '^Supprimer aussi mes données').Count -gt 0 }) 'le dialogue de désinstallation s''ouvre'
        Fermer-ParEchap 'Échap le ferme' { @(Chercher-Actif '^Paramètres$').Count -gt 0 -and @(Chercher '^Supprimer aussi mes données').Count -eq 0 } '^Annuler$'
    }

    Etape 'Appli' { Jouer-Scenario 'Scenario-Appli' }

    Etape 'Désinstallation avec les données' -Vitale {
        if (@(Lire-Processus).Count -eq 0) { $null = Ouvrir-Appli }
        $texte = Desinstaller '05' -AvecDonnees
        if ($texte -match 'sauf ce que l.appli garde') {
            Verifier (Attendre { -not (Test-Path -LiteralPath (Join-Path $donnees 'reglages.json')) } 60) 'les réglages sont effacés'
            Noter "l'appli garde : $(@(Get-ChildItem -LiteralPath $donnees -Force -ErrorAction SilentlyContinue | ForEach-Object Name) -join ', ')"
            if (-not $Montrer) { Remove-Item -LiteralPath $donnees -Recurse -Force -ErrorAction SilentlyContinue }
        }
        else { Verifier (Attendre { -not (Test-Path -LiteralPath $donnees) } 60) 'le dossier de données a disparu' }
        Verifier ([IO.File]::ReadAllText($temoinFamille) -eq 'intact') 'le dossier commun .Aria est intact'
        Verifier (-not (Test-Path -LiteralPath $lien)) 'le raccourci du Bureau est retiré'
        Comparer-Temoin $temoins 'apres-effacement' $tracesAdmises
    }

    if ($passage.zipAncien) {
        Etape "Version d'avant" -Vitale {
            $null = Installer-Appli $exeAncien $passage.versionAncienne '06' -Raccourci
            Passer-Assistant
            Regler-Vitesse
            Jouer-Scenario 'Scenario-Ancienne'
            Quitter-Appli
        }
        Etape 'Mise à jour par le zip' -Vitale {
            $ancien = @(Lire-Journal | ForEach-Object { "$($_.date)$($_.bilan)" })
            $texte = Installer-Appli $exe $passage.version '07'
            Verifier ($texte.Contains($passage.versionAncienne)) 'elle dit quelle version elle remplace'
            $gardees = @(Get-ChildItem -LiteralPath (Join-Path $programme 'versions'), (Join-Path $donnees 'sauvegardes\versions') -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object FullName)
            Verifier (@($gardees | Where-Object { $_ -like "*$($passage.versionAncienne)*" }).Count -gt 0) "la version d'avant est gardée" ($gardees -join ' ; ')
            Verifier ((Lire-Reglage) -match '"vitesse"\s*:\s*"rapide"') 'les réglages sont retrouvés'
            $lus = @(Lire-Journal | ForEach-Object { "$($_.date)$($_.bilan)" })
            $perdues = @($ancien | Where-Object { $lus -notcontains $_ })
            Verifier ($ancien.Count -gt 0 -and $perdues.Count -eq 0) 'le journal garde ses lignes' "$($ancien.Count) lignes, $($perdues.Count) perdues"
            Verifier ((Lire-Cible $lien) -eq $exeInstalle) 'le raccourci lance toujours le programme installé' (Lire-Cible $lien)
            if ($assistantRevient) { Passer-Assistant 30 }
            else { Exiger (Attendre { @(Chercher-Actif '^Paramètres$').Count -gt 0 } 60) 'le menu se lit, sans repasser par l''assistant' }
            Capturer '07-apres'
            Jouer-Scenario 'Scenario-MiseAJour'
        }
    }
    else {
        Etape 'Nouvelle installation' -Vitale {
            $null = Installer-Appli $exe $passage.version '06'
            Passer-Assistant
            Verifier (-not (Test-Path -LiteralPath $lien)) 'sans sa case cochée, aucun raccourci n''est créé'
            Regler-Vitesse
        }
    }

    Etape 'Désinstallation sans les données' {
        if (@(Lire-Processus).Count -eq 0) { $null = Ouvrir-Appli }
        $null = Desinstaller '08'
        Verifier ((Lire-Reglage) -match '"vitesse"\s*:\s*"rapide"') 'les données restent, réglages compris'
        Verifier (Attendre { -not (Test-Path -LiteralPath (Join-Path $donnees 'cache\desinstallation')) } 60) 'la copie qui désinstalle s''est effacée'
        Verifier (-not (Test-Path -LiteralPath $lien)) 'le raccourci du Bureau est retiré'
        $sien = "$([regex]::Escape($donnees))`$"
        Comparer-Temoin $temoins 'apres-desinstallation' $(if ($tracesAdmises -eq '^$') { $sien } else { "$sien|$tracesAdmises" })
    }
}
catch {
    $faute = "ARRET $($_.Exception.Message) ($(Split-Path -Leaf "$($_.InvocationInfo.ScriptName)"), ligne $($_.InvocationInfo.ScriptLineNumber))"
    [IO.File]::AppendAllText($bilan, "$('{0:HH:mm:ss}' -f (Get-Date)) $($faute -replace '\s+', ' ')`r`n")
}
finally {
    if ($transcrit) { try { $null = Stop-Transcript } catch { Write-Warning $_.Exception.Message } }
    [IO.File]::AppendAllText($bilan, "$('{0:HH:mm:ss}' -f (Get-Date)) FIN`r`n")
    # L'hôte arrête le bac dès qu'il lit FIN. S'il n'est plus là pour le faire, le bac s'éteint seul : resté ouvert, il
    # bloquerait les essais des autres applis.
    if ($dansLeBac) { Start-Sleep -Seconds 180; shutdown.exe /s /t 5 }
}
