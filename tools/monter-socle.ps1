<#
.SYNOPSIS
Lit et monte le socle partagé (crate aria-coeur) dans tous les manifestes Cargo du dépôt ; appelé par le workflow
« Monter le socle ».

.DESCRIPTION
Une appli peut avoir plusieurs crates qui prennent aria-coeur (par exemple appli\ et coeur\) : monter l'une sans l'autre
compilerait deux versions du socle. Ce script lit donc tous les Cargo.toml que git suit, refuse deux versions
différentes, et les monte ensemble.

  Lire     écrit la version commune du socle (X.Y.Z), ou s'arrête si elle manque ou si les crates divergent ;
  Monter   réécrit le tag de aria-coeur dans chaque manifeste, puis relit pour le prouver ; écrit un chemin par ligne ;
  Node     prépare la version de Node.js à installer : .node-version s'il existe, sinon, si .github\workflows\tests.yml
           fixe une version, un .node-version posé à la racine (git ne le suit pas, le workflow ne le commite jamais) ;
           sans l'un ni l'autre, rien : le workflow garde le Node du runner. Écrit d'où vient la version.
  Fichiers reprend les fichiers du socle commun tels qu'ils sont au tag vX.Y.Z du dépôt modèle : la liste
           (tools/socle.txt de ce tag, elle comprise) et chaque fichier qu'elle nomme, octet pour octet, posés dans
           l'index. Un fichier que la liste ne nomme plus reste. Écrit les chemins qui changent ; avec -Montrer, les
           écrit sans rien poser. Un de ces fichiers porte une retouche que git n'a pas encore : le script s'arrête
           avant de rien poser, et la nomme.

Ne touche ni Cargo.lock ni le paquet de l'interface : le workflow s'en charge.

    .\tools\monter-socle.ps1 -Action Lire
    .\tools\monter-socle.ps1 -Action Monter -Vers 2.17.0
    .\tools\monter-socle.ps1 -Action Fichiers -Vers 2.17.0 -Montrer
#>
[CmdletBinding()]
param(
    # Ce que le script fait (voir la description).
    [ValidateSet('Lire', 'Monter', 'Node', 'Fichiers')]
    [string]$Action,

    # Dossier du dépôt ; par défaut celui qui est au-dessus de tools\.
    [string]$Depot,

    # Pour Monter et Fichiers : la version à poser, X.Y.Z.
    [string]$Vers,

    # Pour Fichiers : l'adresse git du dépôt modèle ; par défaut celle de GitHub. Les tests y mettent un dépôt local.
    [string]$Source,

    # Pour Fichiers : essai à blanc, les chemins qui changeraient, sans rien poser.
    [switch]$Montrer
)

# La dépendance sur le socle : la table en ligne ou sur plusieurs lignes, avec son tag vX.Y.Z. Une autre dépendance qui
# porterait le même numéro de tag n'est pas dans cette table, donc n'est jamais touchée.
$motifSocle = '(aria-coeur\s*=\s*\{[^}]*?tag\s*=\s*")v(\d+\.\d+\.\d+)(")'

# Les versions de aria-coeur lues dans un texte de manifeste, dans l'ordre (vide si le tag manque).
function Lire-VersionsDuTexte([string]$texte) {
    return @([regex]::Matches($texte, $motifSocle) | ForEach-Object { $_.Groups[2].Value })
}

# Les manifestes de la liste qui prennent aria-coeur par un tag, avec leur version. Deux versions différentes, ou aucun
# manifeste : une erreur, avant tout changement.
function Lire-Socle([string]$racine, [string[]]$chemins) {
    $socles = New-Object Collections.Generic.List[object]
    foreach ($chemin in $chemins) {
        $texte = [IO.File]::ReadAllText((Join-Path $racine $chemin), [Text.Encoding]::UTF8)
        $versions = @(Lire-VersionsDuTexte $texte | Select-Object -Unique)
        if ($versions.Count -eq 0) { continue }
        if ($versions.Count -gt 1) {
            throw "$chemin prend aria-coeur à deux versions ($($versions -join ', ')) : aligne-les à la main avant de monter."
        }
        $socles.Add([pscustomobject]@{ Chemin = $chemin; Version = $versions[0] })
    }
    if ($socles.Count -eq 0) {
        throw "Aucun Cargo.toml ne prend aria-coeur par un tag vX.Y.Z du dépôt modèle."
    }
    $distinctes = @($socles | ForEach-Object { $_.Version } | Select-Object -Unique)
    if ($distinctes.Count -gt 1) {
        $detail = ($socles | ForEach-Object { "$($_.Chemin) v$($_.Version)" }) -join ', '
        throw "Le dépôt a deux versions du socle ($detail) : aligne-les à la main avant de monter."
    }
    return $socles.ToArray()
}

# Pose la version dans chaque manifeste lu par Lire-Socle, puis relit. Rend les chemins écrits.
function Monter-Socle([string]$racine, [object[]]$socles, [string]$vers) {
    if ($vers -notmatch '^\d+\.\d+\.\d+$') { throw "La version à poser doit s'écrire X.Y.Z (reçu : « $vers »)." }
    $sansBom = New-Object Text.UTF8Encoding $false
    $ecrits = New-Object Collections.Generic.List[string]
    foreach ($socle in $socles) {
        $fichier = Join-Path $racine $socle.Chemin
        $texte = [IO.File]::ReadAllText($fichier, [Text.Encoding]::UTF8)
        $neuf = [regex]::Replace($texte, $motifSocle, { param($m) $m.Groups[1].Value + 'v' + $vers + $m.Groups[3].Value })
        [IO.File]::WriteAllText($fichier, $neuf, $sansBom)
        $ecrits.Add($socle.Chemin)
    }
    $relus = @(Lire-Socle $racine $ecrits.ToArray() | Where-Object { $_.Version -ne $vers })
    if ($relus.Count -gt 0) { throw "La montée à v$vers n'a pas pris dans $($relus[0].Chemin)." }
    return $ecrits.ToArray()
}

# La version de Node.js de l'appli, pour que setup-node la lise dans .node-version (le workflow n'écrit jamais une version
# en dur). Rend d'où elle vient : « .node-version » (déjà là, on n'y touche pas), « tests.yml » (posé à la racine d'après
# la CI de l'appli : seul un numéro 24, 24.1 ou 24.1.0 passe) ou « runner » (aucune, le Node du runner).
function Poser-VersionNode([string]$racine) {
    $fichier = Join-Path $racine '.node-version'
    if (Test-Path -LiteralPath $fichier -PathType Leaf) { return '.node-version' }
    $tests = Join-Path $racine '.github/workflows/tests.yml'
    if (Test-Path -LiteralPath $tests -PathType Leaf) {
        $texte = [IO.File]::ReadAllText($tests, [Text.Encoding]::UTF8)
        $lu = [regex]::Match($texte, '(?m)^\s*node-version\s*:\s*["'']?(\d+(\.\d+){0,2})["'']?\s*$')
        if ($lu.Success) {
            [IO.File]::WriteAllText($fichier, $lu.Groups[1].Value + "`n", (New-Object Text.UTF8Encoding $false))
            return 'tests.yml'
        }
    }
    return 'runner'
}

# Les Cargo.toml que git suit, depuis la racine, avec des barres obliques.
function Lister-Manifeste([string]$racine) {
    # Sous Windows PowerShell 5.1, un avertissement de git sur sa sortie d'erreur arrêterait le script.
    $ErrorActionPreference = 'Continue'
    $lus = @(git -C $racine -c core.quotepath=false ls-files -- '*Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw "git ls-files a échoué dans $racine." }
    return @($lus | Where-Object { $_ -and (Split-Path -Leaf $_) -ceq 'Cargo.toml' })
}

# Les chemins d'un texte de tools/socle.txt : un par ligne, sans commentaire ni ligne vide. La liste vient d'un autre
# dépôt : un chemin qui sortirait du dépôt, viserait .git, porterait une syntaxe de git (« : ») ou serait un workflow est
# refusé. Les workflows ont des marqueurs propres à chaque appli, et le jeton d'Actions ne peut pas les pousser.
function Lire-ListeSocle([string]$texte) {
    $chemins = New-Object Collections.Generic.List[string]
    foreach ($ligne in ($texte -split "`r?`n")) {
        $chemin = $ligne.Trim()
        if (-not $chemin -or $chemin.StartsWith('#')) { continue }
        $morceaux = $chemin.Split('/')
        $refuse = $chemin.Contains('\') -or $chemin.Contains(':') -or $chemin.StartsWith('/') -or
            @($morceaux | Where-Object { $_ -eq '' -or $_ -eq '.' -or $_ -eq '..' }).Count -gt 0 -or
            $morceaux[0] -eq '.git' -or $chemin -like '.github/workflows/*'
        if ($refuse) { throw "tools/socle.txt du modèle nomme un chemin refusé : « $chemin »." }
        $chemins.Add($chemin)
    }
    if ($chemins.Count -eq 0) { throw "tools/socle.txt du modèle ne nomme aucun fichier." }
    return $chemins.ToArray()
}

# Les fichiers de la liste dont le contenu sur le disque n'est ni celui du dernier commit, ni celui à reprendre : une
# retouche que git n'a pas encore, ou un brouillon qu'il ne suit pas. Les reprendre les écraserait sans copie.
function Chercher-Retouche([string]$racine, [string]$commit, [string[]]$chemins) {
    $ici = @($chemins | Where-Object { Test-Path -LiteralPath (Join-Path $racine $_) -PathType Leaf })
    if ($ici.Count -eq 0) { return }
    # L'empreinte que git donnerait à chaque fichier, dans l'ordre : fins de ligne du dépôt comprises.
    $empreintes = @(git -C $racine hash-object -- $ici)
    if ($LASTEXITCODE -ne 0 -or $empreintes.Count -ne $ici.Count) { throw 'git hash-object a échoué sur les fichiers du socle.' }
    $connus = New-Object Collections.Generic.HashSet[string]
    foreach ($version in 'HEAD', $commit) {
        # Chaque entrée : « mode type empreinte<TAB>chemin ».
        $entrees = @(git -C $racine -c core.quotepath=false --literal-pathspecs ls-tree -r $version -- $ici)
        if ($LASTEXITCODE -ne 0) { throw "git ls-tree a échoué sur $version." }
        foreach ($entree in $entrees) { $null = $connus.Add($entree.Split(' ', 3)[2]) }
    }
    for ($i = 0; $i -lt $ici.Count; $i++) {
        if (-not $connus.Contains("$($empreintes[$i])`t$($ici[$i])")) { $ici[$i] }
    }
}

# Reprend les fichiers du socle commun au tag vX.Y.Z de la source : la liste de ce tag et les fichiers qu'elle nomme,
# posés par git (octet pour octet, dans l'index et l'arbre de travail). Rend les chemins qui diffèrent de HEAD ; avec
# $montrer, les rend sans rien poser. Une retouche que git n'a pas encore arrête la reprise avant qu'elle ne pose rien.
function Reprendre-FichiersSocle([string]$racine, [string]$source, [string]$vers, [bool]$montrer) {
    if ($vers -notmatch '^\d+\.\d+\.\d+$') { throw "La version à reprendre doit s'écrire X.Y.Z (reçu : « $vers »)." }
    # Sous Windows PowerShell 5.1, un message de git sur sa sortie d'erreur arrêterait le script : seul le code compte.
    $ErrorActionPreference = 'Continue'
    # Sans --depth : git tiendrait ensuite le clone de l'appli pour partiel. L'historique du modèle pèse 3 Mo.
    $sortie = @(git -C $racine fetch --quiet --no-tags -- $source "refs/tags/v$vers" 2>&1)
    if ($LASTEXITCODE -ne 0) { throw "Le tag v$vers du dépôt modèle ne se lit pas : $($sortie -join ' ')" }
    $commit = "$(git -C $racine rev-parse --verify --quiet 'FETCH_HEAD^{commit}')".Trim()
    if ($LASTEXITCODE -ne 0 -or -not $commit) { throw "Le tag v$vers du dépôt modèle ne mène à aucun commit." }
    $liste = @(git -C $racine show "${commit}:tools/socle.txt" 2>$null)
    if ($LASTEXITCODE -ne 0) { throw "Le tag v$vers du dépôt modèle n'a pas de tools/socle.txt." }
    $chemins = Lire-ListeSocle ($liste -join "`n")
    # Chemins pris tels quels par git, sans joker : --literal-pathspecs. Chaque entrée : « mode type empreinte<TAB>chemin ».
    $entrees = @(git -C $racine -c core.quotepath=false --literal-pathspecs ls-tree -r $commit -- $chemins)
    if ($LASTEXITCODE -ne 0) { throw "git ls-tree a échoué sur le tag v$vers." }
    $presents = New-Object Collections.Generic.List[string]
    foreach ($entree in $entrees) {
        $morceaux = $entree.Split("`t", 2)
        # Un fichier ordinaire seulement : un lien symbolique pourrait viser hors du dépôt, un sous-module n'est pas un fichier.
        if ($morceaux[0] -notmatch '^100(644|755) blob ') { throw "tools/socle.txt de v$vers nomme autre chose qu'un fichier : « $($morceaux[1]) »." }
        $presents.Add($morceaux[1])
    }
    $absents = @($chemins | Where-Object { -not $presents.Contains($_) })
    if ($absents.Count -gt 0) { throw "tools/socle.txt de v$vers nomme des fichiers absents de ce tag : $($absents -join ', ')." }
    $changes = @(git -C $racine -c core.quotepath=false --literal-pathspecs diff --name-only HEAD $commit -- $chemins)
    if ($LASTEXITCODE -ne 0) { throw "git diff a échoué entre HEAD et le tag v$vers." }
    if ($changes.Count -eq 0) { return $changes }
    $retouches = @(Chercher-Retouche $racine $commit $chemins)
    if ($retouches.Count -gt 0) {
        $dit = "la reprise écraserait des retouches que git n'a pas encore : $($retouches -join ', '). Commite-les, ou annule-les."
        if (-not $montrer) { throw "Rien n'a été repris, $dit" }
        Write-Warning "Sans -Montrer, $dit"
    }
    if ($montrer) { return $changes }
    $sortie = @(git -C $racine --literal-pathspecs checkout $commit -- $chemins 2>&1)
    if ($LASTEXITCODE -ne 0) { throw "Les fichiers du socle de v$vers n'ont pas pu être posés : $($sortie -join ' ')" }
    return $changes
}

# Appelé comme un script : une action. Chargé par « . » (les tests) : seules les fonctions sont définies.
if ($MyInvocation.InvocationName -ne '.') {
    Set-StrictMode -Version Latest
    $ErrorActionPreference = 'Stop'
    if (-not $Depot) { $Depot = Split-Path -Parent $PSScriptRoot }
    switch ($Action) {
        'Lire' { (Lire-Socle $Depot (Lister-Manifeste $Depot))[0].Version }
        'Monter' { Monter-Socle $Depot (Lire-Socle $Depot (Lister-Manifeste $Depot)) $Vers }
        'Node' { Poser-VersionNode $Depot }
        'Fichiers' {
            # Écrit en morceaux : init.ps1 remplace le nom du dépôt modèle par celui de l'appli partout ailleurs.
            if (-not $Source) { $Source = 'https://github.com/ZedjeK/' + 'Aria-' + 'Modele' + '.git' }
            Reprendre-FichiersSocle $Depot $Source $Vers $Montrer.IsPresent
        }
        default { throw 'Dis ce qu''il faut faire : -Action Lire, Monter, Node ou Fichiers.' }
    }
}
