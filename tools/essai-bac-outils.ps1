<#
.SYNOPSIS
Les gestes d'un essai dans Windows Sandbox : lancer l'appli, lire sa fenêtre, cliquer, cocher, photographier.

.DESCRIPTION
Fichier du socle commun : le même dans toutes les applis et dans le dépôt modèle. Il ne se lance pas seul :
essai-bac-passage.ps1 le charge dans le bac, après avoir posé les variables qu'il lit, et joue le scénario de l'appli
avec ces mêmes gestes.

L'appli se pilote par l'accessibilité de Windows (UI Automation). Chaque détour d'ici vient d'un passage raté :

- la fenêtre s'ouvre avant son contenu : un bouton s'attend, il ne se cherche pas une fois ;
- WebView2 peut rendre « ANNULER » pour « Annuler » : les noms se comparent sans la casse ;
- une case se coche par le focus puis Espace : son motif d'accessibilité change l'image sans prévenir l'appli ;
- l'image arrive parfois longtemps après le contenu : une photo se reprend tant que la fenêtre est vide ;
- un élément absent est un échec, jamais un contrôle réussi ;
- la page se vide un instant quand la fenêtre se redessine : une lecture unique y verrait tout absent ;
- un geste d'accessibilité laisse parfois les touches à une fenêtre interne de WebView2 : elles se rendent à la page avant
  chaque appui, et le bilan le dit.

À blanc ($Montrer), aucun geste ne sort du dossier de résultats, et un contrôle se note sans verdict.
#>
#Requires -Version 5.1
# Le script qui charge ce fichier pose : $Montrer, $Resultats, $bilan, $nomExe, $programme, $donnees, $exeInstalle,
# $profilUtilisateur, $bureau, $elevee, $etapesVoulues, $boutonAssistant et $assistantRevient.

$utf8 = New-Object Text.UTF8Encoding $false

# --- Le bilan -------------------------------------------------------------------------------------------------------
function Ecrire([string]$ligne) {
    $texte = '{0:HH:mm:ss} {1}' -f (Get-Date), $ligne
    [IO.File]::AppendAllText($bilan, "$texte`r`n", $utf8)
    Write-Host $texte
}
function Noter([string]$message) { Ecrire "INFO  $($message -replace '\s+', ' ')" }
# Un contrôle : OK ou ECHEC, avec ce qui a été lu. À blanc, rien n'est lu : il se note, sans verdict.
function Verifier([bool]$condition, [string]$message, [string]$preuve = '') {
    $verdict = if ($Montrer) { 'BLANC' } elseif ($condition) { 'OK   ' } else { 'ECHEC' }
    $suite = if ($preuve) { " | $($preuve -replace '\s+', ' ')" } else { '' }
    Ecrire "$verdict $message$suite"
}
# Un contrôle dont la suite dépend : raté, il arrête l'étape.
function Exiger([bool]$condition, [string]$message, [string]$preuve = '') {
    Verifier $condition $message $preuve
    if (-not $condition -and -not $Montrer) { throw "la suite dépend de « $message »" }
}
# Une étape ratée laisse jouer les autres. -Vitale : elle arrête le passage, et -Etapes ne l'écarte jamais.
function Etape([string]$nom, [scriptblock]$corps, [switch]$Vitale) {
    if (-not $Vitale -and $etapesVoulues.Count -gt 0 -and
        @($etapesVoulues | Where-Object { $nom -like "*$_*" }).Count -eq 0) {
        Noter "étape « $nom » non demandée"
        return
    }
    Ecrire "=== $nom"
    try { & $corps }
    catch {
        $ou = "$($_.Exception.Message) ($(Split-Path -Leaf "$($_.InvocationInfo.ScriptName)"), ligne $($_.InvocationInfo.ScriptLineNumber))"
        # Même à blanc : c'est une faute du script, et l'essai à blanc sert à la voir.
        Ecrire "ECHEC étape « $nom » jouée jusqu'au bout | $($ou -replace '\s+', ' ')"
        Capturer ('erreur-' + ($nom -replace '\W+', '-')) -Secondes 0
        if ($Vitale) { throw }
    }
}

# --- Windows --------------------------------------------------------------------------------------------------------
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
Add-Type -Namespace AriaBac -Name Win -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr apres, int x, int y, int l, int ha, uint options);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int etat);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr a, IntPtr b);
[DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr a, IntPtr b, uint options, uint ms, out IntPtr r);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint o, int x, int y, uint d, UIntPtr e);
[DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr OpenProcess(uint droits, bool herite, int id);
[DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);
[DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr h);
[DllImport("ntdll.dll")] public static extern int NtResumeProcess(IntPtr h);
[DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint fil, ref Saisie s);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder nom, int taille);
[DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr h);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr processus);
[DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
[DllImport("user32.dll")] static extern bool AttachThreadInput(uint moi, uint sien, bool lier);
[DllImport("user32.dll")] static extern IntPtr SetFocus(IntPtr h);
public struct Rect { public int Gauche, Haut, Droite, Bas; }
public struct Saisie { public int Taille, Etat; public IntPtr Active, Clavier, Souris, Menu, Deplacee, Curseur; public Rect Zone; }
// Ce que Windows dit de la fenêtre au premier plan : celle qui reçoit les touches, et si un menu les retient.
public static Saisie LireSaisie() {
    Saisie s = new Saisie(); s.Taille = Marshal.SizeOf(typeof(Saisie));
    GetGUIThreadInfo(0, ref s);
    return s;
}
public static string Classe(IntPtr h) { System.Text.StringBuilder nom = new System.Text.StringBuilder(256); GetClassName(h, nom, 256); return nom.ToString(); }
// Donne les touches à cette fenêtre. Windows ne le permet qu'au fil qui la possède : le nôtre s'y lie le temps du geste.
public static void DonnerTouches(IntPtr h) {
    uint moi = GetCurrentThreadId(), sien = GetWindowThreadProcessId(h, IntPtr.Zero);
    if (!AttachThreadInput(moi, sien, true)) return;
    try { SetFocus(h); } finally { AttachThreadInput(moi, sien, false); }
}
// Met un processus en pause et le relance seul après ce délai, quoi que fasse le script entre-temps.
public static string Suspendre(int id, int ms) {
    IntPtr h = OpenProcess(0x0800, false, id);
    if (h == IntPtr.Zero) return "refusé, erreur " + Marshal.GetLastWin32Error();
    int code = NtSuspendProcess(h);
    System.Threading.Thread fil = new System.Threading.Thread(delegate() {
        System.Threading.Thread.Sleep(ms); NtResumeProcess(h); CloseHandle(h);
    });
    fil.Start();
    return "code " + code;
}
// Les points nettement différents de leur voisin de gauche : une fenêtre vide n'en a presque aucun, une page en a des milliers.
public static int Traits(byte[] a) {
    int n = 0;
    for (int i = 4; i + 3 < a.Length; i += 4)
        if (Math.Abs(a[i]-a[i-4]) + Math.Abs(a[i+1]-a[i-3]) + Math.Abs(a[i+2]-a[i-2]) > 60) n++;
    return n;
}
'@
$null = [AriaBac.Win]::SetProcessDPIAware()
$graphique = [Drawing.Graphics]::FromHwnd([IntPtr]::Zero)
$echelle = $graphique.DpiX / 96
$graphique.Dispose()
$uia = [Windows.Automation.AutomationElement]

# Vrai dès que la condition l'est ; faux passé le délai. À blanc, la condition est évaluée une fois, pour ses fautes.
function Attendre([scriptblock]$condition, [int]$secondes = 15) {
    if ($Montrer) { $null = & $condition; return $true }
    $limite = (Get-Date).AddSeconds($secondes)
    while ($true) {
        if (& $condition) { return $true }
        if ((Get-Date) -ge $limite) { return $false }
        Start-Sleep -Milliseconds 400
    }
}
function Patienter([double]$secondes) { if (-not $Montrer) { Start-Sleep -Milliseconds ([int]($secondes * 1000)) } }

# --- L'appli : processus et fenêtres --------------------------------------------------------------------------------
function Lire-Processus { if ($Montrer) { return @() }; return @(Get-Process -Name $nomExe -ErrorAction SilentlyContinue) }
function Sans-Processus([int]$secondes = 40) { return (Attendre { @(Lire-Processus).Count -eq 0 } $secondes) }
# Tout est administrateur dans le bac : une appli qui ne l'est pas y refuse de s'installer. Elle part donc sans ces droits.
function Lancer([string]$exe, [string]$arguments = '') {
    if ($Montrer) { Noter "(à blanc) lancerait $exe $arguments"; return }
    if ($elevee) {
        if ($arguments) { Start-Process -FilePath $exe -ArgumentList $arguments -WorkingDirectory (Split-Path -Parent $exe) }
        else { Start-Process -FilePath $exe -WorkingDirectory (Split-Path -Parent $exe) }
        return
    }
    $commande = "\`"$exe\`" $arguments".Trim()
    Start-Process -FilePath "$env:windir\System32\runas.exe" -ArgumentList '/trustlevel:0x20000', "`"$commande`"" -WindowStyle Hidden
}
function Lister-Fenetre {
    $toutes = New-Object Collections.Generic.List[object]
    foreach ($p in @(Lire-Processus)) {
        $siennes = New-Object Windows.Automation.PropertyCondition ($uia::ProcessIdProperty), $p.Id
        try {
            foreach ($f in $uia::RootElement.FindAll([Windows.Automation.TreeScope]::Children, $siennes)) {
                if (-not [AriaBac.Win]::IsWindowVisible([IntPtr]$f.Current.NativeWindowHandle)) { continue }
                # tao, tray-icon et l'instance unique gardent des fenêtres techniques, « visibles » pour Windows.
                if ($f.Current.ClassName -notmatch '^(Tao Thread Event Target|tray_icon_app|.+-sic)$') { $toutes.Add($f) }
            }
        }
        catch { continue }
    }
    return $toutes.ToArray()
}
# La plus grande fenêtre de l'appli, hors boîtes de message.
function Lire-Fenetre {
    $trouvee = $null; $surface = 0
    foreach ($f in @(Lister-Fenetre)) {
        try {
            $c = $f.Current.BoundingRectangle
            if ($f.Current.ClassName -ne '#32770' -and -not $c.IsEmpty -and $c.Width * $c.Height -gt $surface) {
                $surface = $c.Width * $c.Height; $trouvee = $f
            }
        }
        catch { continue }
    }
    return $trouvee
}
# Le texte d'une boîte de message de Windows ouverte par l'appli, ou rien.
function Lire-Boite {
    foreach ($f in @(Lister-Fenetre)) {
        try { if ($f.Current.ClassName -eq '#32770') { return "$($f.Current.Name)`n$(Lire-Contenu $f)" } } catch { continue }
    }
    return ''
}
# Par sa croix (WM_CLOSE) : le clic par l'accessibilité n'y passe pas toujours.
function Fermer-Boite {
    if ($Montrer) { return }
    foreach ($f in @(Lister-Fenetre)) {
        if ($f.Current.ClassName -eq '#32770') { $null = [AriaBac.Win]::PostMessage([IntPtr]$f.Current.NativeWindowHandle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
    }
}
# Ce qu'une étape ratée laisse ouvert ne doit pas fausser la suivante.
function Vider-Processus {
    $restes = @(Lire-Processus)
    if ($restes.Count -eq 0) { return }
    Noter "$($restes.Count) processus de l'appli restait ouvert : arrêté de force"
    $restes | Stop-Process -Force -ErrorAction SilentlyContinue
    $null = Sans-Processus 10
}
# La fenêtre répond-elle à Windows ? Le dit sans rien lire de son contenu.
function Repond-Elle {
    $h = Lire-Poignee; $r = [IntPtr]::Zero
    if ($h -eq [IntPtr]::Zero) { return $false }
    return ([AriaBac.Win]::SendMessageTimeout($h, 0, [IntPtr]::Zero, [IntPtr]::Zero, 2, 5000, [ref]$r) -ne [IntPtr]::Zero)
}

# --- Lire la fenêtre ------------------------------------------------------------------------------------------------
function Lire-Contenu($element) {
    if ($null -eq $element) { return '' }
    $lignes = New-Object Collections.Generic.List[string]
    $demande = New-Object Windows.Automation.CacheRequest
    $demande.Add($uia::NameProperty)
    $actif = $demande.Activate()
    try {
        foreach ($e in $element.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)) {
            $n = $e.Cached.Name
            if ($n -and ($lignes.Count -eq 0 -or $lignes[$lignes.Count - 1] -ne $n)) { $lignes.Add($n) }
        }
    }
    catch { $lignes.Add("(lecture interrompue : $($_.Exception.Message))") }
    finally { $actif.Dispose() }
    return ($lignes -join "`n")
}
function Lire-Texte { return (Lire-Contenu (Lire-Fenetre)) }
# Vide, la fenêtre ne donne que ses titres : quatre lignes. La moindre page en a bien plus.
function Lire-Remplie { return (@((Lire-Texte) -split "`n").Count -ge 6) }
# Garde dans les résultats tout ce que la fenêtre dit, une fois remplie, et le rend.
function Garder-Texte([string]$nom) {
    $null = Attendre { Lire-Remplie } 10
    $t = Lire-Texte
    [IO.File]::WriteAllText((Join-Path $Resultats "$nom.txt"), $t, $utf8)
    return $t
}
# Boutons, cases et cartes de choix dont le nom correspond (expression régulière, sans la casse).
function Chercher([string]$nom) {
    $fenetre = Lire-Fenetre
    if ($null -eq $fenetre) { return @() }
    $types = @([Windows.Automation.ControlType]::Button, [Windows.Automation.ControlType]::CheckBox, [Windows.Automation.ControlType]::RadioButton,
        [Windows.Automation.ControlType]::TabItem, [Windows.Automation.ControlType]::Hyperlink |
            ForEach-Object { New-Object Windows.Automation.PropertyCondition ($uia::ControlTypeProperty), $_ })
    $ou = New-Object Windows.Automation.OrCondition ([Windows.Automation.Condition[]]$types)
    try {
        return @($fenetre.FindAll([Windows.Automation.TreeScope]::Descendants, $ou) |
                Where-Object { try { "$($_.Current.Name)".Trim() -match $nom } catch { $false } })
    }
    catch { return @() }
}
function Chercher-Actif([string]$nom) { return @((Chercher $nom) | Where-Object { $_.Current.IsEnabled }) }
# Les pages du menu latéral du socle, dans l'ordre : ses deux blocs s'appellent « Pages » et « Pages de l'appli ».
function Lister-Page {
    if ($Montrer) { return @('Paramètres') }
    $noms = New-Object Collections.Generic.List[string]
    $fenetre = Lire-Fenetre
    if ($null -eq $fenetre) { return @() }
    $bouton = New-Object Windows.Automation.PropertyCondition ($uia::ControlTypeProperty), ([Windows.Automation.ControlType]::Button)
    foreach ($bloc in 'Pages', "Pages de l'appli") {
        $condition = New-Object Windows.Automation.PropertyCondition ($uia::NameProperty), $bloc
        foreach ($menu in $fenetre.FindAll([Windows.Automation.TreeScope]::Descendants, $condition)) {
            foreach ($b in $menu.FindAll([Windows.Automation.TreeScope]::Descendants, $bouton)) {
                $n = "$($b.Current.Name)".Trim()
                if ($n -and -not $noms.Contains($n)) { $noms.Add($n) }
            }
        }
    }
    return $noms.ToArray()
}
function Lire-Focus { if ($Montrer) { return '' }; try { return "$($uia::FocusedElement.Current.Name)".Trim() } catch { return '' } }

# Une touche Tab, puis le focus qui en résulte. L'accessibilité le dit parfois avec retard : lu trop tôt, c'est l'ancien.
function Avancer-Focus {
    $avant = Lire-Focus
    Appuyer '{TAB}'
    $limite = (Get-Date).AddSeconds(2); $f = Lire-Focus
    while (-not $Montrer -and (-not $f -or $f -eq $avant) -and (Get-Date) -lt $limite) { Start-Sleep -Milliseconds 100; $f = Lire-Focus }
    return $f
}

# Un élément en une ligne : son nom, son genre, sa classe et son processus.
function Dire-Element($element) {
    if ($null -eq $element) { return 'aucun' }
    try {
        $e = $element.Current
        # WebView2 ne donne pas toujours le sien : 0, qui est l'inactivité du système, se lirait « Idle ».
        $processus = if ($e.ProcessId) { (Get-Process -Id $e.ProcessId).Name } else { 'processus non dit' }
        return "« $("$($e.Name)".Trim()) » ($($e.ControlType.ProgrammaticName -replace '^ControlType\.', ''), $($e.ClassName), $processus)"
    }
    catch { return "illisible : $($_.Exception.Message)" }
}
# Où vont les touches : la fenêtre au premier plan, celle que Windows sert, et l'élément que donne l'accessibilité.
function Dire-Clavier {
    if ($Montrer) { return 'non lu' }
    $saisie = [AriaBac.Win]::LireSaisie()
    $dire = { param($poignee) if ($poignee -eq [IntPtr]::Zero) { 'aucune' } else { try { Dire-Element ($uia::FromHandle($poignee)) } catch { "illisible : $($_.Exception.Message)" } } }
    $actif = try { $uia::FocusedElement } catch { $null }
    # 0x1C : un menu, le menu système ou un menu surgissant est ouvert, et garde les touches pour lui.
    $menu = if ($saisie.Etat -band 0x1C) { ' ; un menu ouvert retient les touches' } else { '' }
    return "premier plan $(& $dire ([AriaBac.Win]::GetForegroundWindow())) ; touches vers $(& $dire $saisie.Clavier) ; focus $(Dire-Element $actif)$menu"
}
# Un contrôle du clavier a manqué : le bilan garde de quoi dire si la touche s'est perdue ou si l'appli l'a ignorée. Rien
# n'est rejoué : un second essai qui passe cacherait un vrai défaut.
function Garder-Clavier([string]$nom, [string]$avant) {
    $apres = Dire-Clavier
    Noter "$nom, avant : $avant"
    Noter "$nom, après : $apres"
    Capturer "$nom-manque" -Secondes 0
}

# --- Agir -----------------------------------------------------------------------------------------------------------
function Lire-Poignee { $f = Lire-Fenetre; if ($null -eq $f) { return [IntPtr]::Zero }; return [IntPtr]$f.Current.NativeWindowHandle }
function Lire-Cadre { $r = New-Object AriaBac.Win+Rect; $null = [AriaBac.Win]::GetWindowRect((Lire-Poignee), [ref]$r); return $r }
# Un clic tenu : relâché aussitôt, il peut laisser la fenêtre dans un état que l'utilisateur ne verrait jamais.
function Cliquer-Point([int]$x, [int]$y) {
    if ($Montrer) { return }
    $null = [AriaBac.Win]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 150
    [AriaBac.Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 80
    [AriaBac.Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 400
}
# Au premier plan, par un clic sur le titre de la page. Jamais Alt : elle ouvre le menu de la fenêtre, qui retient tout.
function Activer-Fenetre {
    if ($Montrer) { return }
    $h = Lire-Poignee
    if ([AriaBac.Win]::GetForegroundWindow() -eq $h) { return }
    $c = Lire-Cadre
    Cliquer-Point ($c.Gauche + [int](($c.Droite - $c.Gauche) * 0.45)) ($c.Haut + [int](82 * $echelle))
    $null = [AriaBac.Win]::SetForegroundWindow($h)
    Start-Sleep -Milliseconds 400
    if ([AriaBac.Win]::GetForegroundWindow() -ne $h) { Noter "la fenêtre n'a pas pris le premier plan" }
}
# En pixels logiques, comme dans tauri.conf.json. Windows ne tient pas compte ici de la taille minimale de l'appli.
function Dimensionner([int]$largeur, [int]$hauteur) {
    if ($Montrer) { return }
    $h = Lire-Poignee
    $null = [AriaBac.Win]::ShowWindow($h, 9)
    $null = [AriaBac.Win]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, [int]($largeur * $echelle), [int]($hauteur * $echelle), 0x44)
    Start-Sleep -Milliseconds 1200
}
# La fenêtre que Windows sert au clavier, et sa classe.
function Lire-Clavier { $h = [AriaBac.Win]::LireSaisie().Clavier; return [pscustomobject]@{ Poignee = $h; Classe = [AriaBac.Win]::Classe($h) } }
function Donner-ALaMere([IntPtr]$poignee) { [AriaBac.Win]::DonnerTouches([AriaBac.Win]::GetParent($poignee)); Start-Sleep -Milliseconds 150 }
# Après un geste d'accessibilité, Windows sert parfois une fenêtre interne de WebView2, et la page n'entend plus rien. Les
# touches reviennent à sa fenêtre mère, sans clic : le foyer de la page ne bouge pas. Toujours noté, jamais caché.
function Rendre-Clavier {
    $sert = Lire-Clavier
    if ($sert.Classe -ne 'Chrome_RenderWidgetHostHWND') { return }
    Donner-ALaMere $sert.Poignee
    $issue = if ((Lire-Clavier).Classe -ne $sert.Classe) { 'rendues à la page avant l''appui' } else { 'pas rendues, l''appui risque de se perdre' }
    Noter "les touches allaient à $($sert.Classe), fenêtre interne de WebView2 : $issue"
}
# Des touches, à la façon de SendKeys : '{TAB}', '{ESC}', ' '.
function Appuyer([string]$touches, [int]$ms = 200) {
    if ($Montrer) { return }
    Rendre-Clavier
    [Windows.Forms.SendKeys]::SendWait($touches)
    Start-Sleep -Milliseconds $ms
}
function Actionner($element) {
    $motif = $null
    if ($element.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$motif)) { $motif.Invoke(); return }
    if ($element.TryGetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern, [ref]$motif)) { $motif.Select(); return }
    Activer-Fenetre; $element.SetFocus(); Start-Sleep -Milliseconds 400; Appuyer '{ENTER}'
}
# L'écran « en cours » du socle rend inerte la page derrière lui, qui ne se lit alors plus.
function Voir-Ecran { return @(Chercher-Actif '^Continuer en arri.re-plan$').Count -gt 0 }
# Sa carte rouge reste jusqu'à « Fermer ». La croix de la fenêtre s'appelle « Fermer » aussi : la carte a le plus bas.
function Voir-Echec { return ((Lire-Texte) -match "L.opération s.est arrêtée avant la fin") }
function Fermer-Echec {
    if ($Montrer -or -not (Voir-Echec)) { return }
    $deux = @(Chercher-Actif '^Fermer$' | Sort-Object { $_.Current.BoundingRectangle.Top })
    if ($deux.Count -lt 2) { return }
    Noter "carte rouge fermée par le script : $(((Lire-Texte) -split "`n" | Where-Object { $_ -match ' : échec\. ' }) -join ' ')"
    try { Actionner $deux[-1] } catch { return }
    Start-Sleep -Milliseconds 400
}
# Attend que l'écran « en cours » parte de lui-même. Faux s'il est encore là, ou s'il a fini en échec.
function Finir-Ecran([int]$secondes = 60) {
    if ($Montrer) { return $true }
    $limite = (Get-Date).AddSeconds($secondes); $calme = 0
    while ((Get-Date) -lt $limite) {
        if (Voir-Echec) { return $false }
        if (Voir-Ecran) { $calme = 0 } else { $calme++ }
        # Il ne paraît qu'au bout d'une seconde : une seule lecture sans lui ne prouve rien.
        if ($calme -ge 5) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return $false
}
# Actionne un bouton : le dernier de ce nom, car un dialogue vient après la page ; -Premier pour le menu. Faux, et un
# ECHEC au bilan, s'il n'est pas là ou reste grisé. L'écran « en cours » qui le cache passe en arrière-plan.
function Cliquer([string]$nom, [int]$secondes = 15, [switch]$Premier) {
    if ($Montrer) { Noter "(à blanc) cliquerait $nom"; return $true }
    $limite = (Get-Date).AddSeconds($secondes)
    while ($true) {
        $tous = @(Chercher-Actif $nom)
        if ($tous.Count -gt 0) {
            $e = if ($Premier) { $tous[0] } else { $tous[-1] }
            # L'élément peut disparaître entre sa lecture et le geste : la page vient de se redessiner.
            try { Actionner $e; Start-Sleep -Milliseconds 1200; return $true }
            catch { Noter "clic repris sur $nom : $($_.Exception.Message)" }
        }
        elseif (Voir-Ecran) { try { Actionner (Chercher-Actif '^Continuer en arri.re-plan$')[-1] } catch { Start-Sleep -Milliseconds 200 } }
        if ((Get-Date) -ge $limite) { break }
        Start-Sleep -Milliseconds 400
    }
    Verifier $false "le bouton $nom est là et actif" "la fenêtre répond à Windows : $(Repond-Elle)"
    $repere = 'introuvable-' + ($nom -replace '\W', '')
    $null = Garder-Texte $repere
    Capturer $repere -Secondes 0
    return $false
}
# On, Off, True, False, « absente », suivi de « (inactive) » si elle est grisée.
function Lire-Case([string]$nom, [int]$secondes = 10) {
    $limite = (Get-Date).AddSeconds($secondes)
    while ($true) {
        $e = @(Chercher $nom)
        # Elle peut disparaître entre sa découverte et sa lecture.
        try {
            if ($e.Count -gt 0) {
                $motif = $null
                $etat = 'sans état'
                if ($e[-1].TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$motif)) { $etat = [string]$motif.Current.ToggleState }
                elseif ($e[-1].TryGetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern, [ref]$motif)) { $etat = [string]$motif.Current.IsSelected }
                if (-not $e[-1].Current.IsEnabled) { $etat += ' (inactive)' }
                return $etat
            }
        }
        catch { $null = $_ }
        if ($Montrer -or (Get-Date) -ge $limite) { return 'absente' }
        Start-Sleep -Milliseconds 400
    }
}
# Change une case ou une carte de choix, comme au clavier. Vrai si son état a changé.
function Basculer([string]$nom) {
    if ($Montrer) { Noter "(à blanc) basculerait $nom"; return $true }
    if (-not (Attendre { @(Chercher-Actif $nom).Count -gt 0 })) { Verifier $false "la case $nom est là et active" (Lire-Case $nom); return $false }
    $avant = Lire-Case $nom
    for ($essai = 1; $essai -le 3; $essai++) {
        Activer-Fenetre
        $tous = @(Chercher-Actif $nom)
        if ($tous.Count -eq 0) { Start-Sleep -Milliseconds 500; continue }
        try { $tous[-1].SetFocus() } catch { Start-Sleep -Milliseconds 500; continue }
        # Sans cela, Espace peut tomber sur la case d'avant, et la décocher.
        if (-not (Attendre { (Lire-Focus) -match $nom } 5)) { Noter "le focus n'a pas rejoint $nom (essai $essai) : « $(Lire-Focus) »"; continue }
        Appuyer ' '
        # Certaines cases attendent Windows avant de changer : appuyer trop tôt une deuxième fois les remettrait.
        if (Attendre { (Lire-Case $nom) -notin $avant, 'absente' } 8) { return $true }
        Noter "Espace sans effet sur $nom (essai $essai)"
    }
    return $false
}
# Coche si ce n'est pas déjà fait.
function Cocher([string]$nom) {
    if ((Lire-Case $nom) -match '^(On|True)') { return $true }
    return ((Basculer $nom) -and ($Montrer -or (Lire-Case $nom) -match '^(On|True)'))
}
# Échap doit fermer ce qui est ouvert : $ferme dit si c'est fait. Raté, l'échec compte et garde ses preuves, puis $bouton
# referme : resté ouvert, le dialogue ferait tomber les contrôles suivants. La touche n'est jamais rejouée.
function Fermer-ParEchap([string]$message, [scriptblock]$ferme, [string]$bouton, [string]$repere = 'clavier-echap') {
    Activer-Fenetre
    $avant = Dire-Clavier
    Appuyer '{ESC}'
    $obei = Attendre $ferme 10
    Verifier $obei $message
    if ($obei -and -not $Montrer) { return }
    Garder-Clavier $repere $avant
    # Un vrai clic : il rend aussi les touches à la page, si une fenêtre interne de WebView2 les retenait.
    # Le plus bas de ce nom : la croix de la fenêtre s'appelle « Fermer » aussi.
    $tous = @(Chercher-Actif $bouton | Sort-Object { $_.Current.BoundingRectangle.Top })
    if ($tous.Count -gt 0 -and -not (& $ferme)) {
        $c = $tous[-1].Current.BoundingRectangle
        Cliquer-Point ([int]($c.X + $c.Width / 2)) ([int]($c.Y + $c.Height / 2))
    }
    Verifier (Attendre $ferme 10) "le bouton $bouton le referme, pour la suite"
}
function Aller([string]$page) { $ok = Cliquer "^$([regex]::Escape($page))`$" -Premier; Patienter 1; return $ok }
# Met en pause un processus ou un service de Windows, repris seul après ce délai. L'écran « en cours » ne paraît qu'au
# bout d'une seconde : pour le voir finir en échec, il faut une opération qui bloque, pas une qui refuse aussitôt.
function Suspendre([string]$quoi, [int]$secondes) {
    if ($Montrer) { Noter "(à blanc) suspendrait $quoi pendant $secondes s"; return }
    $service = Get-CimInstance Win32_Service -Filter "Name='$($quoi -replace "[^\w.-]", '')'" -ErrorAction SilentlyContinue
    $ids = if ($service -and $service.ProcessId) { @($service.ProcessId) } else { @(Get-Process -Name $quoi -ErrorAction SilentlyContinue | ForEach-Object Id) }
    if ($ids.Count -eq 0) { throw "ni service ni processus « $quoi » à suspendre" }
    foreach ($id in $ids) { Noter "$quoi ($id) suspendu $secondes s : $([AriaBac.Win]::Suspendre($id, $secondes * 1000))" }
}

# --- Photos ---------------------------------------------------------------------------------------------------------
function Photographier {
    $ecran = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $r = Lire-Cadre
    $zone = [Drawing.Rectangle]::Intersect($ecran, [Drawing.Rectangle]::FromLTRB($r.Gauche, $r.Haut, $r.Droite, $r.Bas))
    if ($zone.Width -lt 50 -or $zone.Height -lt 50) { $zone = $ecran }
    $image = New-Object Drawing.Bitmap $zone.Width, $zone.Height
    $dessin = [Drawing.Graphics]::FromImage($image)
    $dessin.CopyFromScreen($zone.Location, [Drawing.Point]::Empty, $zone.Size)
    $dessin.Dispose()
    return $image
}
# Au centre seulement : le fond d'écran qui dépasse au bord et la barre de titre feraient passer une fenêtre noire pour
# une fenêtre pleine.
function Mesurer-Image([Drawing.Bitmap]$image) {
    $zone = New-Object Drawing.Rectangle ([int]($image.Width * 0.1)), ([int]($image.Height * 0.1)), ([int]($image.Width * 0.8)), ([int]($image.Height * 0.8))
    $centre = $image.Clone($zone, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $tout = New-Object Drawing.Rectangle 0, 0, $zone.Width, $zone.Height
    $verrou = $centre.LockBits($tout, [Drawing.Imaging.ImageLockMode]::ReadOnly, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $octets = New-Object byte[] ($verrou.Stride * $zone.Height)
    [Runtime.InteropServices.Marshal]::Copy($verrou.Scan0, $octets, 0, $octets.Length)
    $centre.UnlockBits($verrou)
    $centre.Dispose()
    return [AriaBac.Win]::Traits($octets)
}
# Photographie la fenêtre, et recommence toutes les 3 s tant qu'elle est vide : dans le bac, l'image peut arriver plus
# d'une demi-minute après le contenu. Restée vide, la photo est gardée et le bilan dit qu'elle ne prouve rien.
function Capturer([string]$nom, [int]$secondes = 75) {
    if ($Montrer) { return }
    try {
        $chrono = [Diagnostics.Stopwatch]::StartNew()
        while ($true) {
            $image = Photographier
            $traits = Mesurer-Image $image
            if ($traits -ge 1500 -or $chrono.Elapsed.TotalSeconds -ge $secondes) { break }
            $image.Dispose(); Start-Sleep -Seconds 3
        }
        $image.Save((Join-Path $Resultats "$nom.png"), [Drawing.Imaging.ImageFormat]::Png)
        $image.Dispose()
        if ($traits -lt 1500) { Noter "photo $nom : fenêtre vide ($traits traits), ne prouve rien" }
        elseif ($chrono.Elapsed.TotalSeconds -gt 5) { Noter "photo $nom : image venue au bout de $([int]$chrono.Elapsed.TotalSeconds) s" }
    }
    catch { Noter "photo $nom impossible : $($_.Exception.Message)" }
}

# --- Fichiers et registre -------------------------------------------------------------------------------------------
function Lire-Journal {
    $f = Join-Path $donnees 'journal.json'
    for ($i = 0; $i -lt 5; $i++) {
        if (-not (Test-Path -LiteralPath $f)) { return @() }
        try { $lu = [IO.File]::ReadAllText($f, [Text.Encoding]::UTF8) | ConvertFrom-Json; return @($lu | ForEach-Object { $_ }) }
        catch { Start-Sleep -Milliseconds 60 }
    }
    return @()
}
function Compter-Montee { return @((Lire-Journal) | Where-Object { $_.bilan -eq 'interface montée' }).Count }
# Garde le journal de l'appli dans les résultats, et refuse une ligne de plantage ou d'erreur d'interface.
function Garder-Journal([string]$nom) {
    $f = Join-Path $donnees 'journal.json'
    if (Test-Path -LiteralPath $f) { Copy-Item -LiteralPath $f -Destination (Join-Path $Resultats "$nom.json") -Force }
    $lignes = @(Lire-Journal)
    $fautes = @($lignes | Where-Object { $_.type -in 'plantage', 'interface' })
    Verifier ($lignes.Count -gt 0 -and $fautes.Count -eq 0) "le journal n'a ni plantage ni erreur d'interface ($nom)" "$($lignes.Count) lignes ; $(($fautes | ForEach-Object { $_.bilan }) -join ' ; ')"
}
function Lire-Reglage {
    $f = Join-Path $donnees 'reglages.json'
    if (Test-Path -LiteralPath $f) { return [IO.File]::ReadAllText($f, [Text.Encoding]::UTF8) }
    return ''
}
# La première ligne de BUILDINFO.txt : le nom et la version du programme installé.
function Lire-Version {
    $f = Join-Path $programme 'BUILDINFO.txt'
    if (Test-Path -LiteralPath $f) { return "$(@([IO.File]::ReadAllLines($f))[0])" }
    return 'aucune'
}
function Lire-Cible([string]$lien) {
    if (-not (Test-Path -LiteralPath $lien)) { return 'aucun raccourci' }
    return (New-Object -ComObject WScript.Shell).CreateShortcut($lien).TargetPath
}
function Lire-Demarrage {
    $c = Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue
    if ($null -eq $c) { return '' }
    return (@($c.PSObject.Properties | Where-Object { "$($_.Value)" -like "*$nomExe*" -and $_.Name -notlike 'PS*' } |
                ForEach-Object { "$($_.Name) = $($_.Value)" }) -join ' ; ')
}
# Ce qu'une appli peut toucher hors de son dossier : relevé avant l'installation et après la désinstallation.
function Relever-Temoin {
    $t = New-Object Collections.Generic.List[string]
    foreach ($d in [Environment]::GetFolderPath('StartMenu'), [Environment]::GetFolderPath('CommonStartMenu')) {
        Get-ChildItem -LiteralPath $d -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object { $t.Add("menu : $($_.FullName)") }
    }
    foreach ($d in $bureau, $profilUtilisateur, $env:LOCALAPPDATA, $env:APPDATA, $env:ProgramData, $env:ProgramFiles, ${env:ProgramFiles(x86)}) {
        Get-ChildItem -LiteralPath $d -Force -ErrorAction SilentlyContinue | ForEach-Object { $t.Add("dossier : $($_.FullName)") }
    }
    foreach ($c in 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run', 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run') {
        $v = Get-Item -LiteralPath $c -ErrorAction SilentlyContinue
        if ($v) { $v.Property | ForEach-Object { $t.Add("démarrage : $c\$_") } }
    }
    foreach ($c in 'HKCU:\Software', 'HKCU:\Software\Classes', 'HKCU:\Software\Classes\AppUserModelId', 'HKLM:\SOFTWARE',
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall') {
        Get-ChildItem -LiteralPath $c -ErrorAction SilentlyContinue | ForEach-Object { $t.Add("registre : $($_.Name)") }
    }
    Get-ScheduledTask -ErrorAction SilentlyContinue | ForEach-Object { $t.Add("tâche : $($_.TaskPath)$($_.TaskName)") }
    Get-Service -ErrorAction SilentlyContinue | ForEach-Object { $t.Add("service : $($_.Name -replace '_[0-9a-f]{4,}$', '')") }
    return @($t | Sort-Object -Unique)
}
# Aucune trace d'Aria en plus de celles d'avant, sauf celles que -Admis (expression régulière) annonce.
function Comparer-Temoin([string[]]$avant, [string]$nom, [string]$admis = '^$') {
    $ecarts = @(Compare-Object -ReferenceObject $avant -DifferenceObject @(Relever-Temoin) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" })
    [IO.File]::WriteAllLines((Join-Path $Resultats "temoins-$nom.txt"), [string[]]$ecarts, $utf8)
    $nous = @($ecarts | Where-Object { $_ -match 'Aria' -and $_ -notmatch $admis })
    Verifier ($nous.Count -eq 0) "aucune trace de l'appli hors de ce qu'elle annonce ($nom)" ($nous -join ' ; ')
}

# --- Gestes composés ------------------------------------------------------------------------------------------------
function Quitter-Appli {
    if (@(Lire-Processus).Count -gt 0) { Lancer $exeInstalle '--quitter' }
    Verifier (Sans-Processus) "l'appli se ferme par --quitter"
}
# Ouvre l'appli installée et rend le délai jusqu'à « interface montée », en secondes. Un assistant qui revient est refermé.
function Ouvrir-Appli([int]$secondes = 90) {
    $avant = Compter-Montee
    $chrono = [Diagnostics.Stopwatch]::StartNew()
    Lancer $exeInstalle
    while (-not $Montrer -and (Compter-Montee) -le $avant -and $chrono.Elapsed.TotalSeconds -lt $secondes) { Start-Sleep -Milliseconds 50 }
    $delai = if ($Montrer) { 0.0 } else { [Math]::Round($chrono.Elapsed.TotalSeconds, 2) }
    if ($assistantRevient) { Passer-Assistant 30 }
    return $delai
}
# L'assistant de premier lancement cache le menu : fermé, puis le menu relu. Sans ce menu, un contrôle d'absence
# réussirait sans rien prouver.
function Passer-Assistant([int]$secondes = 90) {
    if (Attendre { @(Chercher-Actif $boutonAssistant).Count -gt 0 } $secondes) {
        $null = Cliquer $boutonAssistant
        # Juste après le montage, la page peut perdre ce clic. Un seul autre, et noté : un bouton qui n'obéit qu'au
        # second doit se voir.
        if (-not (Attendre { @(Chercher-Actif '^Paramètres$').Count -gt 0 } 10)) {
            $reste = @(Chercher-Actif $boutonAssistant)
            if ($reste.Count -gt 0) {
                Noter "clic sans effet sur $boutonAssistant, l'assistant est encore là : second clic"
                try { Actionner $reste[-1] } catch { Noter "second clic impossible : $($_.Exception.Message)" }
            }
        }
    }
    Exiger (Attendre { @(Chercher-Actif '^Paramètres$').Count -gt 0 } 30) "le menu se lit, assistant fermé"
}
# De l'exe du zip à l'appli relancée depuis son dossier. $raccourci : coche aussi la case du raccourci du Bureau.
function Installer-Appli([string]$exe, [string]$version, [string]$nom, [switch]$Raccourci) {
    Vider-Processus
    $avant = Compter-Montee
    Lancer $exe
    Exiger (Attendre { @(Chercher-Actif '^Installer$').Count -gt 0 } 240) "la $version propose de s'installer" (Lire-Boite)
    if ($Raccourci) { Verifier (Cocher 'raccourci') 'la case du raccourci se coche' (Lire-Case 'raccourci') }
    $texte = Garder-Texte "$nom-proposition"
    Capturer "$nom-proposition"
    $null = Cliquer '^Installer$'
    Exiger (Attendre { @(Lire-Processus | Where-Object { "$($_.Path)" -like "$programme\*" }).Count -gt 0 } 120) "installée, l'appli se relance depuis son dossier" $programme
    Exiger (Attendre { (Compter-Montee) -gt $avant } 180) "son interface se monte"
    Verifier ((Lire-Version) -like "*$version*") "la version installée est la $version" (Lire-Version)
    $pareil = $Montrer -or (Get-FileHash -LiteralPath $exe).Hash -eq (Get-FileHash -LiteralPath $exeInstalle).Hash
    Verifier $pareil "le programme installé est celui du zip"
    return $texte
}
# Par les Paramètres, jusqu'à l'appli fermée et son programme retiré.
function Desinstaller([string]$nom, [switch]$AvecDonnees) {
    $null = Aller 'Paramètres'
    if (-not (Cliquer '^Désinstaller$')) { throw 'le dialogue de désinstallation ne s''est pas ouvert' }
    if ($AvecDonnees) { Verifier (Cocher '^Supprimer aussi mes données') 'la case « Supprimer aussi mes données » se coche' }
    # Dans le bac, la fenêtre peut rester noire quelques secondes après un clic : ce délai se note, il ne se cache pas.
    $debut = Get-Date
    # La page derrière donne aussi ce chemin : il ne compte que lu avec le dialogue.
    $dit = Attendre { $t = Lire-Texte; $t.Contains('Supprimer aussi mes données') -and $t.Contains($donnees) } 20
    Verifier $dit 'le dialogue dit où sont les données' ('lu en {0:0.0} s' -f ((Get-Date) - $debut).TotalSeconds)
    $texte = Garder-Texte "$nom-dialogue"
    Capturer "$nom-dialogue"
    $null = Cliquer '^Désinstaller$'
    Exiger (Attendre { @(Chercher-Actif '^Fermer l.appli$').Count -gt 0 } 120) 'la désinstallation rend son bilan'
    $null = Garder-Texte "$nom-bilan"
    Capturer "$nom-bilan"
    Garder-Journal "$nom-journal"
    $null = Cliquer '^Fermer l.appli$'
    Verifier (Sans-Processus 60) "l'appli se ferme après la désinstallation"
    Verifier (Attendre { -not (Test-Path -LiteralPath $programme) } 60) 'le programme est retiré' $programme
    Verifier ((Lire-Demarrage) -eq '') 'le démarrage avec Windows est retiré' (Lire-Demarrage)
    return $texte
}
