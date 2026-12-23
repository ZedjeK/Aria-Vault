<#
.SYNOPSIS
Compare les versions que cite LICENCES-TIERS.txt à celles que l'appli embarque vraiment, et les corrige.

.DESCRIPTION
Fichier du socle commun : le même dans toutes les applis et dans le dépôt modèle.

Une montée de dépendance change interface\package-lock.json ou rust-toolchain.toml, jamais LICENCES-TIERS.txt : le zip
annonçait alors une police ou une bibliothèque plus ancienne que celle qu'il livre. Le script lit les lignes
« Version : » qui disent venir de ces fichiers, comme celles-ci :

  Version      : paquet npm @fontsource/space-grotesk 5.3.1 (interface\package.json)
  Version      : @tauri-apps/api 2.13.0 et Svelte 5.61.0 (interface\package-lock.json)
  Version      : 1.100.0 (rust-toolchain.toml)

Un paquet npm s'y reconnaît à son nom, majuscules ou non, suivi de sa version. Une ligne écrite autrement n'est ni
jugée ni changée. La liste des crates Rust a son propre script (tools\licences-rust.ps1).

Renvoie un objet par version périmée (Nom, Citee, Embarquee), rien si tout est juste. Rien n'est écrit sans -Corriger.
verifier-release.ps1 refuse une version tant qu'il en reste ; preparer-version.ps1 les corrige.

    .\tools\licences-versions.ps1
    .\tools\licences-versions.ps1 -Corriger
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    # Met la version embarquée à la place de chaque version périmée, sans toucher au reste du fichier.
    [switch]$Corriger
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$racine = Split-Path -Parent $PSScriptRoot

# Le texte d'un fichier du dépôt ; vide s'il n'existe pas.
function Lire([string]$relatif) {
    $chemin = Join-Path $racine $relatif
    if (-not (Test-Path -LiteralPath $chemin -PathType Leaf)) { return '' }
    return [IO.File]::ReadAllText($chemin, [Text.Encoding]::UTF8)
}

# Les paquets npm installés, à la racine de node_modules. Lus au motif : ConvertFrom-Json refuse la clé vide de ce
# fichier. Une table ne distingue pas la casse : « Svelte » y trouve le paquet svelte.
$embarquees = @{}
$motifPaquet = '"node_modules/((?:@[^/"]+/)?[^/"]+)":\s*\{\s*"version":\s*"([^"]+)"'
foreach ($paquet in [regex]::Matches((Lire 'interface\package-lock.json'), $motifPaquet)) {
    $embarquees[$paquet.Groups[1].Value] = $paquet.Groups[2].Value
}
$rust = [regex]::Match((Lire 'rust-toolchain.toml'), '(?m)^\s*channel\s*=\s*"(\d+\.\d+\.\d+)"')

$licences = Lire 'LICENCES-TIERS.txt'
$perimees = New-Object Collections.Generic.List[object]
foreach ($ligne in [regex]::Matches($licences, '(?m)^[ \t]*Version[ \t]*:[^\r\n]*')) {
    if ($ligne.Value -match 'interface[\\/]package(-lock)?\.json') {
        foreach ($cite in [regex]::Matches($ligne.Value, '((?:@[\w.-]+/)?[\w.-]+)\s+(\d+\.\d+\.\d+(?:-[\w.]+)?)')) {
            $nom = $cite.Groups[1].Value
            $version = $cite.Groups[2]
            if (-not $embarquees.ContainsKey($nom) -or $version.Value -ceq $embarquees[$nom]) { continue }
            $perimees.Add([pscustomobject]@{ Nom = $nom; Citee = $version.Value; Embarquee = $embarquees[$nom]; Position = $ligne.Index + $version.Index })
        }
    }
    elseif ($rust.Success -and $ligne.Value -match 'rust-toolchain\.toml') {
        $version = [regex]::Match($ligne.Value, '\d+\.\d+\.\d+')
        if (-not $version.Success -or $version.Value -ceq $rust.Groups[1].Value) { continue }
        $perimees.Add([pscustomobject]@{ Nom = 'Rust'; Citee = $version.Value; Embarquee = $rust.Groups[1].Value; Position = $ligne.Index + $version.Index })
    }
}

if ($Corriger -and $perimees.Count -gt 0) {
    # De la fin vers le début : une version corrigée ne déplace pas celles qui restent.
    for ($i = $perimees.Count - 1; $i -ge 0; $i--) {
        $perimee = $perimees[$i]
        $licences = $licences.Remove($perimee.Position, $perimee.Citee.Length).Insert($perimee.Position, $perimee.Embarquee)
    }
    $fichier = Join-Path $racine 'LICENCES-TIERS.txt'
    $octets = [IO.File]::ReadAllBytes($fichier)
    $marque = $octets.Length -ge 3 -and $octets[0] -eq 0xEF -and $octets[1] -eq 0xBB -and $octets[2] -eq 0xBF
    [IO.File]::WriteAllText($fichier, $licences, (New-Object Text.UTF8Encoding $marque))
}
$perimees | Select-Object -Property Nom, Citee, Embarquee
