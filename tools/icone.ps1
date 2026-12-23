<#
.SYNOPSIS
    Assemble la cartouche de l'appli et en tire l'icône Windows, docs\logo.png, le logo du menu et l'aperçu GitHub.

.DESCRIPTION
    Deux sources (décision 0016) :
      - docs\logo.svg : le A de la famille Aria, le même partout, qui ne se modifie pas ;
      - docs\symbole.svg : le symbole de l'appli, seul dessin qui lui est propre.
    Le nom vient de productName dans appli\tauri.conf.json (« Aria Atlas » donne ATLAS), la promesse de la ligne
    « Promesse » de docs\FICHE.md.

    Le script assemble trois SVG, qui ne se modifient pas à la main :
      - docs\cartouche.svg : la cartouche (en-tête ARIA, vitrine avec le A, pied avec le symbole et le nom) ;
      - docs\icone.svg : la mini-cartouche, lisible en petit (le A, puis le symbole sur une bande orange) ;
      - docs\apercu-github.svg : l'image d'aperçu du dépôt, 1280 x 640, avec toute la promesse : plus elle est longue,
        plus le texte est petit.
    Puis il les rend avec un navigateur sans fenêtre (le halo du A en demande un), Microsoft Edge, à défaut Google Chrome
    ou Brave, et écrit :
      - appli\icons\icon.ico, depuis la mini-cartouche : 16, 24, 32, 48, 64, 128 et 256 pixels, en PNG (exe, barre
        des tâches, raccourci, icône de notification) ;
      - interface\src\logo.svg, copie de la mini-cartouche : le logo du menu latéral ;
      - docs\logo.png, depuis la cartouche : 512 pixels (README) ;
      - docs\apercu-github.png : à déposer à la main dans les réglages du dépôt (Social preview), aucune API ne le fait.
    Les rendus passent par .work\icone\, vidé à chaque lancement. Rien d'autre n'est modifié.

.PARAMETER Navigateur
    Chemin d'un navigateur Chromium à utiliser à la place de celui que le script trouve. msedgewebview2.exe et Opera GX
    ne rendent rien sans fenêtre.

.PARAMETER SansRendu
    Assemble les trois SVG et la copie du menu sans rien rendre : pas besoin de navigateur, mais l'icône Windows et
    les PNG ne sont pas refaits.

.EXAMPLE
    .\tools\icone.ps1

.EXAMPLE
    .\tools\icone.ps1 -SansRendu
#>
[CmdletBinding()]
param(
    [string]$Navigateur,
    [switch]$SansRendu
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$racine = Split-Path -Parent $PSScriptRoot
$sourceA = Join-Path $racine 'docs\logo.svg'
$sourceSymbole = Join-Path $racine 'docs\symbole.svg'
$configuration = Join-Path $racine 'appli\tauri.conf.json'
$fiche = Join-Path $racine 'docs\FICHE.md'
$cartouche = Join-Path $racine 'docs\cartouche.svg'
$mini = Join-Path $racine 'docs\icone.svg'
$apercu = Join-Path $racine 'docs\apercu-github.svg'
$icone = Join-Path $racine 'appli\icons\icon.ico'
$png = Join-Path $racine 'docs\logo.png'
$pngApercu = Join-Path $racine 'docs\apercu-github.png'
$copieMenu = Join-Path $racine 'interface\src\logo.svg'
$travail = Join-Path $racine '.work\icone'
$tailles = @(16, 24, 32, 48, 64, 128, 256)

foreach ($f in $sourceA, $sourceSymbole, $configuration) {
    if (-not (Test-Path -LiteralPath $f)) { throw "$f est introuvable : c'est une source de la cartouche." }
}

# --- Assemblage -----------------------------------------------------------------------------------------------------

# Le contenu d'un SVG, sans sa balise <svg> ni ses commentaires.
function Get-InterieurSvg([string]$chemin) {
    $texte = [IO.File]::ReadAllText($chemin)
    $texte = [regex]::Replace($texte, '(?s)<!--.*?-->', '')
    $m = [regex]::Match($texte, '(?s)<svg\b[^>]*>(.*)</svg>\s*$')
    if (-not $m.Success) { throw "$chemin n'est pas un SVG lisible (balise <svg> attendue autour du dessin)." }
    return $m.Groups[1].Value.Trim()
}

# Un texte sûr dans du SVG.
function ConvertTo-TexteSvg([string]$texte) {
    return [Security.SecurityElement]::Escape($texte)
}

# Les mots du texte en lignes d'au plus $largeur caractères.
function Split-Ligne([string]$texte, [int]$largeur) {
    $lignes = [Collections.Generic.List[string]]::new()
    $courante = ''
    foreach ($mot in ($texte -split '\s+' | Where-Object { $_ })) {
        if ($courante -and ($courante.Length + 1 + $mot.Length) -gt $largeur) {
            $lignes.Add($courante)
            $courante = $mot
        }
        elseif ($courante) { $courante = "$courante $mot" }
        else { $courante = $mot }
    }
    if ($courante) { $lignes.Add($courante) }
    return $lignes.ToArray()
}

$produit = [string]((Get-Content -LiteralPath $configuration -Raw -Encoding UTF8 | ConvertFrom-Json).productName)
$nom = ($produit -replace '^\s*Aria\s+', '').Trim()
if (-not $nom -or $nom -match '\{\{') { throw "productName de appli\tauri.conf.json ne donne pas de nom (lu : « $produit »)." }
$nomCartouche = ConvertTo-TexteSvg $nom.ToUpperInvariant()
$promesse = ''
if (Test-Path -LiteralPath $fiche) {
    $ligne = Get-Content -LiteralPath $fiche -Encoding UTF8 | Where-Object { $_ -match '^\|\s*Promesse\s*\|' } | Select-Object -First 1
    if ($ligne -and $ligne -match '^\|\s*Promesse\s*\|\s*(.+?)\s*\|\s*$' -and $Matches[1] -notmatch '\{\{') { $promesse = $Matches[1] }
}
$a = Get-InterieurSvg $sourceA
$symbole = Get-InterieurSvg $sourceSymbole
if (-not $symbole) { Write-Warning 'docs\symbole.svg est vide : la cartouche reste sans symbole.' }

# Le nom tient dans le pied de la cartouche : au-delà de 112 unités (environ 8 lettres), il est resserré.
$largeurNom = $nomCartouche.Length * 14
$resserre = if ($largeurNom -gt 112) { ' textLength="112" lengthAdjust="spacingAndGlyphs"' } else { '' }
$attributsSymbole = 'fill="none" stroke-linecap="round" stroke-linejoin="round"'
$halo = '<filter id="W" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="2.4" result="b"/>' +
    '<feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter>'
$police = "font-family=`"'Space Grotesk','Segoe UI',sans-serif`" font-weight=`"700`""

$dessinCartouche = @"
<path d="M38 4H182L214 36V266H26V16z" fill="#06101f" stroke="#7DF9FF" stroke-width="3" stroke-linejoin="round" filter="url(#W)"/>
<path d="M36 40H204" stroke="#5C8BFF" stroke-width="1.4"/>
<text x="38" y="29" $police font-size="14" letter-spacing="9" fill="#ddebff">ARIA</text>
<g fill="#FF8A1F"><rect x="150" y="19" width="8" height="8"/><rect x="163" y="19" width="8" height="8"/><rect x="176" y="19" width="8" height="8" opacity=".35"/></g>
<rect x="38" y="50" width="164" height="156" fill="#030812" stroke="#1a2d4d" stroke-width="1.5"/>
<svg x="52" y="60" width="136" height="136" viewBox="0 0 160 160">
$a
</svg>
<rect x="38" y="214" width="164" height="42" fill="#030812" stroke="#FF8A1F" stroke-width="2"/>
<path d="M82 214v42" stroke="#FF8A1F" stroke-width="2"/>
<g transform="translate(60 235) scale(1.15)" color="#FF8A1F" stroke="#FF8A1F" stroke-width="2.2" $attributsSymbole>
$symbole
</g>
<text x="142" y="241" text-anchor="middle" $police font-size="16" letter-spacing="4" fill="#ddebff"$resserre>$nomCartouche</text>
"@

$avertissement = '<!-- Écrit par tools\icone.ps1 à partir de docs\logo.svg (le A de la famille) et docs\symbole.svg : ne se modifie pas à la main. -->'
$titre = ConvertTo-TexteSvg "Aria $nom"
$texteCartouche = @"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="-15 0 270 270" width="270" height="270" role="img" aria-label="Logo d'$titre : le A de la famille Aria dans sa cartouche">
$avertissement
<defs>$halo</defs>
$dessinCartouche
</svg>
"@

$texteMini = @"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 160" width="160" height="160" role="img" aria-label="Icône d'$titre">
$avertissement
<path d="M6 3H124L157 36V157H3V6z" fill="#06101f"/>
<svg x="25" y="4" width="110" height="110" viewBox="0 0 160 160">
$a
</svg>
<path d="M3 112H157V157H3z" fill="#FF8A1F"/>
<g transform="translate(80 134.5) scale(1.62)" color="#120900" stroke="#120900" stroke-width="2.6" $attributsSymbole>
$symbole
</g>
<path d="M6 3H124L157 36V157H3V6z" fill="none" stroke="#7DF9FF" stroke-width="6" stroke-linejoin="round"/>
</svg>
"@

# La promesse reste dans les 560 px à droite de la cartouche. Courte, elle garde le grand corps ; plus longue, elle passe
# à un corps plus petit et à plus de lignes. Au-delà, elle est coupée par des points de suspension, et c'est dit.
$mises = @(
    @{ Corps = 30; Largeur = 28; Lignes = 3; Pas = 44 },
    @{ Corps = 26; Largeur = 34; Lignes = 5; Pas = 38 },
    @{ Corps = 22; Largeur = 40; Lignes = 7; Pas = 32 }
)
foreach ($mise in $mises) {
    $lignesPromesse = @(Split-Ligne $promesse $mise.Largeur)
    if ($lignesPromesse.Count -le $mise.Lignes) { break }
}
if ($lignesPromesse.Count -gt $mise.Lignes) {
    $lignesPromesse = @($lignesPromesse | Select-Object -First $mise.Lignes)
    $lignesPromesse[-1] = $lignesPromesse[-1].TrimEnd(',', ';', ':', '.') + '…'
    Write-Warning "La promesse ne tient pas sur l'aperçu GitHub : elle y est coupée. Raccourcis-la dans docs\FICHE.md."
}
$textePromesse = ''
for ($i = 0; $i -lt $lignesPromesse.Count; $i++) {
    $y = 388 + $mise.Pas * $i
    # Un mot plus large que la place est resserré plutôt que de sortir de l'image.
    $serre = if ($lignesPromesse[$i].Length * $mise.Corps * 0.55 -gt 560) { ' textLength="560" lengthAdjust="spacingAndGlyphs"' } else { '' }
    $textePromesse += "<text x=`"700`" y=`"$y`" font-family=`"'Space Grotesk','Segoe UI',sans-serif`" font-size=`"$($mise.Corps)`" fill=`"#93a8c8`"$serre>$(ConvertTo-TexteSvg $lignesPromesse[$i])</text>`n"
}
$texteApercu = @"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1280 640" width="1280" height="640" role="img" aria-label="$titre">
$avertissement
<defs>$halo
<pattern id="grille" width="40" height="40" patternUnits="userSpaceOnUse"><path d="M40 0H0V40" fill="none" stroke="#1a2d4d" stroke-width="1" opacity=".5"/></pattern>
<radialGradient id="halo-bleu" cx="45%" cy="45%" r="55%"><stop offset="0" stop-color="#5C8BFF" stop-opacity=".18"/><stop offset="1" stop-color="#5C8BFF" stop-opacity="0"/></radialGradient>
<radialGradient id="halo-orange" cx="92%" cy="100%" r="45%"><stop offset="0" stop-color="#FF8A1F" stop-opacity=".16"/><stop offset="1" stop-color="#FF8A1F" stop-opacity="0"/></radialGradient>
</defs>
<rect width="1280" height="640" fill="#030812"/>
<rect width="1280" height="640" fill="url(#grille)"/>
<rect width="1280" height="640" fill="url(#halo-bleu)"/>
<rect width="1280" height="640" fill="url(#halo-orange)"/>
<svg x="110" y="70" width="500" height="500" viewBox="-15 0 270 270">
$dessinCartouche
</svg>
<text x="700" y="226" $police font-size="26" letter-spacing="14" fill="#7DF9FF">ARIA</text>
<text x="696" y="330" $police font-size="84" fill="#ddebff">$(ConvertTo-TexteSvg $nom)</text>
$textePromesse</svg>
"@

$utf8 = New-Object Text.UTF8Encoding $false
[IO.File]::WriteAllText($cartouche, $texteCartouche, $utf8)
[IO.File]::WriteAllText($mini, $texteMini, $utf8)
[IO.File]::WriteAllText($apercu, $texteApercu, $utf8)
New-Item -ItemType Directory -Path (Split-Path -Parent $copieMenu) -Force | Out-Null
Copy-Item -LiteralPath $mini -Destination $copieMenu -Force
Write-Host "Assemblés : docs\cartouche.svg, docs\icone.svg, docs\apercu-github.svg et interface\src\logo.svg ($nom)."
if ($SansRendu) {
    Write-Host 'Sans rendu : appli\icons\icon.ico, docs\logo.png et docs\apercu-github.png ne sont pas refaits.'
    return
}

# --- Rendu ----------------------------------------------------------------------------------------------------------

# Le premier navigateur installé sous l'un des dossiers de programmes : Edge d'abord, où qu'il soit (sous
# Edge\Application, ou sous EdgeCore\<version>, la plus haute, comme sur certains Windows 11), puis Google Chrome, puis
# Brave. Rien si aucun n'y est.
function Find-Navigateur([string[]]$dossiers) {
    $connus = 'Microsoft\Edge\Application\msedge.exe', 'Microsoft\EdgeCore', 'Google\Chrome\Application\chrome.exe',
        'BraveSoftware\Brave-Browser\Application\brave.exe'
    foreach ($relatif in $connus) {
        foreach ($dossier in $dossiers) {
            if (-not $dossier) { continue }
            $chemin = Join-Path $dossier $relatif
            if ($relatif -eq 'Microsoft\EdgeCore') {
                if (-not (Test-Path -LiteralPath $chemin -PathType Container)) { continue }
                # Un dossier par version d'Edge : la plus haute qui a son exe.
                $versions = @(Get-ChildItem -LiteralPath $chemin -Directory | Where-Object {
                        $_.Name -match '\A\d+(\.\d+){1,3}\z' -and (Test-Path -LiteralPath (Join-Path $_.FullName 'msedge.exe') -PathType Leaf)
                    } | Sort-Object { [version]$_.Name } -Descending)
                if ($versions.Count -gt 0) { return (Join-Path $versions[0].FullName 'msedge.exe') }
                continue
            }
            if (Test-Path -LiteralPath $chemin -PathType Leaf) { return $chemin }
        }
    }
}

if (-not $Navigateur) {
    $Navigateur = Find-Navigateur @(${env:ProgramFiles(x86)}, $env:ProgramFiles, $env:LOCALAPPDATA)
    if (-not $Navigateur) { throw "Ni Microsoft Edge, ni Google Chrome, ni Brave : indique un navigateur Chromium avec -Navigateur, ou lance avec -SansRendu." }
}
if (-not (Test-Path -LiteralPath $Navigateur)) { throw "Navigateur introuvable : $Navigateur" }
$exeNavigateur = Split-Path -Leaf $Navigateur
Write-Host "Rendu avec $Navigateur"

if (Test-Path -LiteralPath $travail) { Remove-Item -LiteralPath $travail -Recurse -Force }
New-Item -ItemType Directory -Path $travail -Force | Out-Null
Copy-Item -LiteralPath $cartouche, $mini, $apercu -Destination $travail

# Largeur et hauteur d'un PNG, lues dans son en-tête (IHDR, en gros-boutiste).
function Get-TaillePng([byte[]]$octets) {
    if ($octets.Length -lt 24 -or $octets[1] -ne 0x50 -or $octets[2] -ne 0x4E -or $octets[3] -ne 0x47) {
        throw 'le rendu n''est pas une image PNG'
    }
    $fin = [Text.Encoding]::ASCII.GetString($octets, $octets.Length - 8, 4)
    if ($fin -ne 'IEND') { throw 'le rendu est une image PNG incomplète' }
    $lire = { param($i) ([int]$octets[$i] -shl 24) -bor ([int]$octets[$i + 1] -shl 16) -bor ([int]$octets[$i + 2] -shl 8) -bor [int]$octets[$i + 3] }
    return @((& $lire 16), (& $lire 20))
}

# Arrête le processus lancé et, sous Windows, les processus du navigateur restés sur ce profil : ceux de l'utilisateur,
# sur le sien, ne sont pas touchés.
function Stop-Navigateur {
    [CmdletBinding(SupportsShouldProcess)]
    param($processus, [string]$profil)
    if (-not $PSCmdlet.ShouldProcess("$exeNavigateur lancé sur le profil $profil", 'Arrêter')) { return }
    if (-not $processus.HasExited) { Stop-Process -Id $processus.Id -Force -ErrorAction SilentlyContinue }
    if ($env:OS -eq 'Windows_NT') {
        $motif = '*' + $profil + '*'
        Get-CimInstance Win32_Process -Filter "Name = '$($exeNavigateur.Replace("'", "\'"))'" -ErrorAction SilentlyContinue |
            Where-Object { $_.CommandLine -like $motif } |
            ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    }
}

# Rend $fichier (un SVG de $travail) en $largeur x $hauteur pixels, fond transparent, et renvoie les octets du PNG.
# Sans hauteur, le rendu est carré.
function Get-Rendu([string]$fichier, [int]$largeur, [int]$hauteur = 0) {
    if ($hauteur -le 0) { $hauteur = $largeur }
    $taille = "$largeur" + 'x' + "$hauteur"
    $base = [IO.Path]::GetFileNameWithoutExtension($fichier)
    $html = "<!DOCTYPE html><html><head><meta charset=`"utf-8`"><style>html,body{margin:0;background:transparent;overflow:hidden}" +
        "img{display:block;width:${largeur}px;height:${hauteur}px}</style></head><body><img src=`"$fichier`" alt=`"`"></body></html>"
    return , (Get-Capture $html "$base-$taille" $largeur $hauteur)
}

# La planche des petites tailles de l'icône. Edge sans fenêtre cale souvent sur une fenêtre de 64 pixels ou moins
# (#296 : sur la CI, 35 essais ratés sur 260 rendus de 16 à 64 px, aucun sur 208 rendus de 128 px et plus). Les côtés
# plus petits que $seuilPlanche se rendent donc ensemble, côte à côte dans une fenêtre d'au moins $minimumPlanche
# pixels de côté, puis se découpent ; les autres se rendent seuls, comme avant.
$seuilPlanche = 128
$minimumPlanche = 256
# L'écart, en pixels, entre deux côtés de la planche : rien d'une image ne touche la suivante.
$ecartPlanche = 8

# Où chaque côté se pose sur la planche : de gauche à droite, en haut, séparés par $ecart pixels. Rend les places
# (Cote, X) et la taille de la planche, jamais moins de $minimum pixels de côté. Sans effet de bord : tools\tester.ps1
# la vérifie.
function Get-Placement([int[]]$cotes, [int]$ecart, [int]$minimum) {
    $places = New-Object Collections.Generic.List[object]
    $x = 0
    foreach ($cote in $cotes) {
        $places.Add([pscustomobject]@{ Cote = $cote; X = $x })
        $x += $cote + $ecart
    }
    return [pscustomobject]@{
        Places  = $places.ToArray()
        Largeur = [Math]::Max($minimum, $x - $ecart)
        Hauteur = [Math]::Max($minimum, ($cotes | Measure-Object -Maximum).Maximum)
    }
}

# Le morceau ($x, $y, $largeur x $hauteur) d'une image PNG, en PNG 32 bits avec sa transparence. Les pixels sont
# recopiés tels quels, sans mise à l'échelle.
function Get-Decoupe([byte[]]$png, [int]$x, [int]$y, [int]$largeur, [int]$hauteur) {
    Add-Type -AssemblyName System.Drawing
    $entree = New-Object IO.MemoryStream (, $png)
    $planche = New-Object Drawing.Bitmap $entree
    try {
        $zone = New-Object Drawing.Rectangle $x, $y, $largeur, $hauteur
        $morceau = $planche.Clone($zone, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
        try {
            $sortie = New-Object IO.MemoryStream
            $morceau.Save($sortie, [Drawing.Imaging.ImageFormat]::Png)
            return , $sortie.ToArray()
        }
        finally { $morceau.Dispose() }
    }
    finally {
        $planche.Dispose()
        $entree.Dispose()
    }
}

# Rend $fichier à chacun des côtés de $cotes en une seule capture : la planche, puis un découpage par côté. Rend un
# tableau de PNG, dans l'ordre de $cotes.
function Get-RenduPlanche([string]$fichier, [int[]]$cotes) {
    $plan = Get-Placement $cotes $ecartPlanche $minimumPlanche
    $base = [IO.Path]::GetFileNameWithoutExtension($fichier)
    $images = ($plan.Places | ForEach-Object {
            "<img src=`"$fichier`" alt=`"`" style=`"left:$($_.X)px;width:$($_.Cote)px;height:$($_.Cote)px`">"
        }) -join ''
    $html = "<!DOCTYPE html><html><head><meta charset=`"utf-8`"><style>html,body{margin:0;background:transparent;overflow:hidden}" +
        "img{display:block;position:absolute;top:0}</style></head><body>$images</body></html>"
    $planche = Get-Capture $html "$base-planche" $plan.Largeur $plan.Hauteur
    $rendus = New-Object Collections.Generic.List[object]
    foreach ($place in $plan.Places) { $rendus.Add((Get-Decoupe $planche $place.X 0 $place.Cote $place.Cote)) }
    return , $rendus.ToArray()
}

# Capture la page $html en $largeur x $hauteur pixels, fond transparent, et renvoie les octets du PNG. $nom nomme la
# page, l'image et les journaux dans $travail.
function Get-Capture([string]$html, [string]$nom, [int]$largeur, [int]$hauteur) {
    $taille = "$largeur" + 'x' + "$hauteur"
    $page = Join-Path $travail "$nom.html"
    $image = Join-Path $travail "$nom.png"
    [IO.File]::WriteAllText($page, $html, (New-Object Text.UTF8Encoding $false))
    $adresse = [Uri]::new($page, [UriKind]::Absolute).AbsoluteUri
    # On attend l'image, pas la fin du navigateur : sous Windows, le processus lancé ne rend pas toujours la main une fois
    # la capture écrite, et il lui arrive de caler sans rien écrire. Dès que le PNG est complet (taille stable), le
    # navigateur et ses processus annexes sont arrêtés ; sinon, après 20 s, il est arrêté et relancé, 3 essais au plus. Un
    # profil par essai : un navigateur resté ouvert sur le même profil recevrait la commande à la place du nouveau. Un
    # argument qui contient une espace est mis entre guillemets ; ses messages vont dans un journal par essai.
    $essais = 3
    $journaux = @()
    $prete = $false
    for ($essai = 1; $essai -le $essais -and -not $prete; $essai++) {
        $profil = Join-Path $travail "profil-$nom-$essai"
        $journal = Join-Path $travail "navigateur-$nom-$essai.txt"
        $journaux += $journal
        if (Test-Path -LiteralPath $image) { Remove-Item -LiteralPath $image -Force }
        $arguments = @(
            '--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run', '--no-default-browser-check',
            '--force-device-scale-factor=1', '--default-background-color=00000000',
            "--user-data-dir=$profil", '--disable-crash-reporter',
            "--window-size=$largeur,$hauteur", "--screenshot=$image", $adresse
        )
        $ligne = ($arguments | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } }) -join ' '
        $processus = Start-Process -FilePath $Navigateur -ArgumentList $ligne -PassThru -NoNewWindow `
            -RedirectStandardError $journal -RedirectStandardOutput "$journal.sortie"
        $limite = (Get-Date).AddSeconds(20)
        $taillePrecedente = -1
        while ((Get-Date) -lt $limite) {
            Start-Sleep -Milliseconds 250
            if (Test-Path -LiteralPath $image) {
                $actuelle = (Get-Item -LiteralPath $image).Length
                if ($actuelle -gt 0 -and $actuelle -eq $taillePrecedente) { $prete = $true; break }
                $taillePrecedente = $actuelle
            }
            elseif ($processus.HasExited) { break }
        }
        Stop-Navigateur $processus $profil
        if (-not $prete -and $essai -lt $essais) {
            Write-Host "  $exeNavigateur n'a rien rendu en $taille px (essai $essai sur $essais) : nouvel essai."
        }
    }
    if (-not $prete) {
        foreach ($j in $journaux) {
            Write-Host "--- $j"
            if (Test-Path -LiteralPath $j) { Get-Content -LiteralPath $j -Tail 30 | ForEach-Object { Write-Host "    $_" } }
        }
        throw "Le rendu en $taille px n'a rien donné après $essais essais de 20 s ; les journaux de $exeNavigateur sont ci-dessus."
    }
    $octets = [IO.File]::ReadAllBytes($image)
    $lu = Get-TaillePng $octets
    if ($lu[0] -ne $largeur -or $lu[1] -ne $hauteur) {
        throw "Le rendu en $taille px fait $($lu[0]) x $($lu[1]) : le navigateur n'a pas respecté la taille demandée."
    }
    return , $octets
}

# Les petites tailles sur une planche, les grandes seules ; $images garde l'ordre de $tailles.
$petites = @($tailles | Where-Object { $_ -lt $seuilPlanche })
$parCote = @{}
if ($petites.Count -gt 0) {
    Write-Host "Rendu de l'icône en $($petites -join ', ') px, sur une planche"
    $rendus = Get-RenduPlanche 'icone.svg' $petites
    for ($i = 0; $i -lt $petites.Count; $i++) { $parCote[$petites[$i]] = $rendus[$i] }
}
foreach ($taille in @($tailles | Where-Object { $_ -ge $seuilPlanche })) {
    Write-Host "Rendu de l'icône en $taille px"
    $parCote[$taille] = Get-Rendu 'icone.svg' $taille
}
$images = @($tailles | ForEach-Object { , $parCote[$_] })
Write-Host 'Rendu de la cartouche en 512 px'
$grand = Get-Rendu 'cartouche.svg' 512
Write-Host "Rendu de l'aperçu GitHub en 1280 x 640 px"
$imageApercu = Get-Rendu 'apercu-github.svg' 1280 640

# Le fichier .ico : un en-tête, une entrée par taille (256 s'écrit 0), puis les PNG à la suite.
$flux = New-Object IO.MemoryStream
$ecrivain = New-Object IO.BinaryWriter $flux
$ecrivain.Write([uint16]0)
$ecrivain.Write([uint16]1)
$ecrivain.Write([uint16]$tailles.Count)
$position = 6 + 16 * $tailles.Count
for ($i = 0; $i -lt $tailles.Count; $i++) {
    $cote = if ($tailles[$i] -ge 256) { 0 } else { $tailles[$i] }
    $ecrivain.Write([byte]$cote)
    $ecrivain.Write([byte]$cote)
    $ecrivain.Write([byte]0)
    $ecrivain.Write([byte]0)
    $ecrivain.Write([uint16]1)
    $ecrivain.Write([uint16]32)
    $ecrivain.Write([uint32]$images[$i].Length)
    $ecrivain.Write([uint32]$position)
    $position += $images[$i].Length
}
foreach ($octets in $images) { $ecrivain.Write($octets) }
$ecrivain.Flush()

New-Item -ItemType Directory -Path (Split-Path -Parent $icone) -Force | Out-Null
[IO.File]::WriteAllBytes($icone, $flux.ToArray())
[IO.File]::WriteAllBytes($png, $grand)
[IO.File]::WriteAllBytes($pngApercu, $imageApercu)

# Le dossier de travail (gardé si un processus le tient encore : .work\ n'est pas suivi par git).
Remove-Item -LiteralPath $travail -Recurse -Force -ErrorAction SilentlyContinue

Write-Host "Écrits : appli\icons\icon.ico ($($tailles -join ', ') px), docs\logo.png (512 px), docs\apercu-github.png (1280 x 640 px)."
