<#
.SYNOPSIS
Dit quels fichiers la release d'une appli joint en plus de son zip.

.DESCRIPTION
Fichier du socle commun. empaqueter.ps1 exige chacun de ces fichiers dans .work\en-plus\ et les joint avec leur .sha256 ;
publier.ps1 refuse un brouillon auquel il en manque un, ou qui en porte un autre.

La liste est dans tools\release-en-plus.txt, propre à l'appli : un nom de fichier par ligne, sans dossier, {VERSION}
remplacé par la version, « # » pour un commentaire. Sans ce fichier, rien n'est joint en plus.

    .\tools\release-en-plus.ps1 -Version 1.4.0
#>
[CmdletBinding()]
param(
    # La version de l'appli, sans le « v » : elle remplace {VERSION} dans les noms.
    [Parameter(Mandatory)]
    [string]$Version
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$liste = Join-Path $PSScriptRoot 'release-en-plus.txt'
if (-not (Test-Path -LiteralPath $liste -PathType Leaf)) { return }

$noms = New-Object Collections.Generic.List[string]
foreach ($ligne in [IO.File]::ReadAllLines($liste, [Text.Encoding]::UTF8)) {
    $texte = $ligne.Trim().TrimStart([char]0xFEFF)
    if (-not $texte -or $texte.StartsWith('#')) { continue }
    $nom = $texte.Replace('{VERSION}', $Version)
    # GitHub renomme un fichier joint qui porte une espace ou un caractère spécial, et gh lit « # » comme un libellé.
    if ($nom -notmatch '\A[A-Za-z0-9]([A-Za-z0-9_.-]*[A-Za-z0-9_-])?\z') {
        throw "tools\release-en-plus.txt : « $texte » n'est pas un nom de fichier simple (lettres sans accent, chiffres, « . », « _ », « - »)."
    }
    if ($nom -like '*.sha256') { throw "tools\release-en-plus.txt : « $texte » : le .sha256 de chaque fichier est fait par empaqueter.ps1." }
    if ($noms -contains $nom) { throw "tools\release-en-plus.txt : « $texte » est écrit deux fois." }
    $noms.Add($nom)
}
return $noms.ToArray()
