<#
.SYNOPSIS
Joue un essai sans rien afficher : ses fenêtres s'ouvrent sur un bureau de Windows à part, invisible.

.DESCRIPTION
Fichier du socle commun : le même dans toutes les applis et dans le dépôt modèle.

Un essai qui ouvre l'appli prend l'écran et le clavier de la personne qui travaille ou regarde un film à côté. Ce
script crée un second bureau dans ta session, y lance la commande, et attend sa fin. Tout ce que la commande lance
s'ouvre là aussi : ni fenêtre, ni changement de premier plan chez toi. L'accessibilité de Windows (UI Automation), les
captures par PrintWindow, les messages postés à une fenêtre et les fenêtres « Ouvrir » ou « Enregistrer » y marchent.

À la fin, ce que la commande a laissé ouvert est fermé et dit : une appli oubliée là serait invisible. Une commande qui
dépasse -Secondes est arrêtée avec tout ce qu'elle a lancé, et le script échoue. Sinon, il rend son code de retour.

Ce qu'un essai en sourdine ne prouve pas, à jouer à l'écran :
- le menu de l'icône de notification, et tout ce qui lit la position de la souris : Windows la refuse à ce bureau ;
- une durée lue dans la fenêtre : la page se croit cachée, et elle est ralentie. La mémoire, elle, se mesure ;
- la vraie souris et le vrai clavier (SendInput, SendKeys) : ils restent sur ton bureau.

Le presse-papiers et le son restent communs avec ta session : un essai qui s'en sert se remarque.

    .\tools\essai-sourdine.ps1 -Commande 'pwsh -NoProfile -File .work\essai.ps1'
    .\tools\essai-sourdine.ps1 -Commande 'pwsh -NoProfile -File tools\essai-profil.ps1 -Exe .work\sortie\Aria-Nom.exe -Secrets cle'

.EXAMPLE
.\tools\essai-sourdine.ps1 -Commande 'pwsh -NoProfile -File .work\essai.ps1' -Secondes 300 -Sortie .work\essai.txt
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    # La ligne de commande de l'essai, jouée depuis la racine du dépôt.
    [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string]$Commande,
    # Le temps laissé à la commande avant de l'arrêter.
    [ValidateRange(1, 14400)][int]$Secondes = 1200,
    # Garde aussi ce que la commande écrit dans ce fichier ; il se lit pendant l'essai. Sinon, tout s'affiche à la fin.
    [ValidateNotNullOrEmpty()][string]$Sortie
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not ('Aria.Sourdine' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Aria
{
    // Un processus et sa descendance, sur un bureau à part et dans un groupe (« job ») que Windows ferme avec lui.
    public static class Sourdine
    {
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct Demarrage
        {
            public int Taille; public string Reserve, Bureau, Titre;
            public int X, Y, L, H, Colonnes, Lignes, Remplissage, Drapeaux; public short Montrer, Reserve2;
            public IntPtr Reserve3, Entree, Sortie, Erreurs;
        }
        [StructLayout(LayoutKind.Sequential)]
        struct Processus { public IntPtr Poignee, Fil; public int Id, IdFil; }
        [StructLayout(LayoutKind.Sequential)]
        struct Limites
        {
            public long TempsProcessus, TempsGroupe; public uint Drapeaux; public UIntPtr Min, Max; public uint Nombre;
            public UIntPtr Affinite; public uint Priorite, Ordonnancement; public ulong E1, E2, E3, E4, E5, E6;
            public UIntPtr MemoireProcessus, MemoireGroupe, Pic1, Pic2;
        }
        [StructLayout(LayoutKind.Sequential)]
        struct Compte { public long T1, T2, T3, T4; public uint Fautes, Total, Actifs, Arretes; }

        [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        static extern IntPtr CreateDesktop(string nom, IntPtr a, IntPtr b, int c, uint droits, IntPtr securite);
        [DllImport("user32.dll")]
        static extern bool CloseDesktop(IntPtr bureau);
        [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        static extern bool CreateProcess(string appli, string commande, IntPtr a, IntPtr b, bool herite, uint drapeaux, IntPtr env, string dossier, ref Demarrage debut, out Processus lance);
        [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        static extern IntPtr CreateJobObject(IntPtr securite, string nom);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool SetInformationJobObject(IntPtr groupe, int classe, ref Limites valeur, int taille);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool QueryInformationJobObject(IntPtr groupe, int classe, out Compte valeur, int taille, IntPtr rendu);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool AssignProcessToJobObject(IntPtr groupe, IntPtr processus);
        [DllImport("kernel32.dll")]
        static extern bool TerminateJobObject(IntPtr groupe, uint code);
        [DllImport("kernel32.dll")]
        static extern bool TerminateProcess(IntPtr processus, uint code);
        [DllImport("kernel32.dll")]
        static extern uint ResumeThread(IntPtr fil);
        [DllImport("kernel32.dll")]
        static extern uint WaitForSingleObject(IntPtr poignee, uint ms);
        [DllImport("kernel32.dll")]
        static extern bool GetExitCodeProcess(IntPtr processus, out int code);
        [DllImport("kernel32.dll")]
        static extern bool CloseHandle(IntPtr poignee);

        static Exception Refus(string quoi) { return new Win32Exception(Marshal.GetLastWin32Error(), quoi + " : " + new Win32Exception(Marshal.GetLastWin32Error()).Message); }

        static uint Actifs(IntPtr groupe)
        {
            Compte compte;
            return QueryInformationJobObject(groupe, 1, out compte, Marshal.SizeOf(typeof(Compte)), IntPtr.Zero) ? compte.Actifs : 0;
        }

        // Rend le code de retour, le nombre de programmes encore ouverts à la fin, et si la durée a été dépassée.
        public static int[] Jouer(string nom, string commande, string dossier, uint secondes)
        {
            IntPtr bureau = CreateDesktop(nom, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
            if (bureau == IntPtr.Zero) throw Refus("Windows refuse le bureau à part");
            IntPtr groupe = IntPtr.Zero;
            Processus lance = new Processus();
            try
            {
                groupe = CreateJobObject(IntPtr.Zero, null);
                Limites limites = new Limites();
                limites.Drapeaux = 0x2000; // tout s'arrête avec le groupe, même si ce script est tué
                if (groupe == IntPtr.Zero || !SetInformationJobObject(groupe, 9, ref limites, Marshal.SizeOf(typeof(Limites)))) throw Refus("Windows refuse le groupe de l'essai");
                Demarrage debut = new Demarrage();
                debut.Taille = Marshal.SizeOf(typeof(Demarrage));
                debut.Bureau = "winsta0\\" + nom;
                // Sans console, et arrêté le temps d'entrer dans le groupe : rien n'en sort.
                if (!CreateProcess(null, commande, IntPtr.Zero, IntPtr.Zero, false, 0x08000004, IntPtr.Zero, dossier, ref debut, out lance)) throw Refus("la commande ne se lance pas");
                if (!AssignProcessToJobObject(groupe, lance.Poignee)) { Exception refus = Refus("Windows refuse le groupe de l'essai"); TerminateProcess(lance.Poignee, 1); throw refus; }
                ResumeThread(lance.Fil);
                bool fini = WaitForSingleObject(lance.Poignee, secondes * 1000) == 0;
                int code = -1;
                if (fini)
                {
                    GetExitCodeProcess(lance.Poignee, out code);
                    // Une appli fermée met un instant à rendre ses processus.
                    for (int n = 0; n < 50 && Actifs(groupe) > 0; n++) System.Threading.Thread.Sleep(100);
                }
                int restes = (int)Actifs(groupe);
                TerminateJobObject(groupe, 1);
                return new int[] { code, restes, fini ? 0 : 1 };
            }
            finally
            {
                if (lance.Fil != IntPtr.Zero) CloseHandle(lance.Fil);
                if (lance.Poignee != IntPtr.Zero) CloseHandle(lance.Poignee);
                if (groupe != IntPtr.Zero) CloseHandle(groupe);
                CloseDesktop(bureau);
            }
        }
    }
}
'@
}

$racine = Split-Path -Parent $PSScriptRoot
$garder = [bool]$Sortie
if ($garder) {
    $Sortie = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Sortie)
    # Sans son dossier, la redirection échouerait sans un mot.
    $null = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Sortie))
}
else { $Sortie = Join-Path ([IO.Path]::GetTempPath()) "aria-sourdine-$([guid]::NewGuid().ToString('N')).txt" }

# cmd redirige la sortie dans un fichier ; la console de l'essai est en UTF-8, pour garder les accents. PSModulePath est
# vidé : Windows PowerShell perdrait des commandes (Get-FileHash) avec les modules de PowerShell 7.
$ligne = 'cmd.exe /d /s /c "chcp 65001 >nul & set "PSModulePath=" & {0} > "{1}" 2>&1"' -f $Commande, $Sortie
try {
    Write-Host "Essai en sourdine, $Secondes s au plus : $Commande"
    $code, $restes, $depasse = [Aria.Sourdine]::Jouer("aria-sourdine-$PID-$([guid]::NewGuid().ToString('N').Substring(0, 8))", $ligne, $racine, $Secondes)
    if (Test-Path -LiteralPath $Sortie) { Write-Host ([IO.File]::ReadAllText($Sortie, [Text.Encoding]::UTF8).TrimEnd()) }
}
finally {
    if (-not $garder -and (Test-Path -LiteralPath $Sortie)) { Remove-Item -LiteralPath $Sortie -Force }
}
if ($depasse) { throw "L'essai a dépassé $Secondes s : il est arrêté, avec tout ce qu'il avait lancé." }
if ($restes -gt 0) { Write-Warning "$restes programme(s) laissé(s) ouvert(s) par l'essai, sans que rien ne les montre : fermé(s)." }
exit $code
