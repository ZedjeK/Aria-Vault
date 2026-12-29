# Contribuer

Ce dépôt suit le contrat des applis de la famille, [docs/CONTRAT.md](docs/CONTRAT.md) : il fait foi. Une modification
qui change un comportement met à jour le contrat (dans le dépôt modèle), la fiche projet, le README (dont « Limites à
connaître ») et le CHANGELOG dans la même pull request. Le README décrit la version publiée : ce qui n'est pas encore
sorti va dans « Non publié » du CHANGELOG, et dans le README seulement sous la mention « À partir de la version qui
suivra la X.Y.Z » (contrat, principe 4).

## Langue

Français et tutoiement partout : interface, README, messages d'erreur, commentaires, commits, pull requests, issues.

## Compiler et tester

Il faut Rust, installé par [rustup](https://rustup.rs) (la version est dans `rust-toolchain.toml`), et Node.js (la
version exacte est dans `.node-version`, ou à défaut dans `.github/workflows/tests.yml`, `node-version`). Puis, dans
le dossier du dépôt :

```powershell
rustup toolchain install
.\tools\tester.ps1
.\build.ps1
```

`tester.ps1` lance les contrôles et les tests de l'interface et du Rust ; `build.ps1` construit l'exe dans
`.work\sortie\`. Les deux passent avant tout commit. Le contrôle des dépendances Rust (`cargo deny`, règles dans
`deny.toml`) demande cargo-deny ; sans lui, `tester.ps1` saute ce contrôle et le dit, et la CI le fait.

## Essayer une version

`.\tools\essai-bac.ps1 -Zip <zip> -Ancien <zip de la version d'avant>` joue la version dans Windows Sandbox, sans
toucher à ton poste : installation refusée puis acceptée, chaque page photographiée, réglage gardé, mise à jour,
désinstallation, traces laissées. Il rend les contrôles manqués et garde ses preuves dans `.work\bac\` ; les photos
restent à regarder. `-Montrer` joue tout à blanc, sans ouvrir le bac.

Un parcours propre à l'appli s'écrit dans `tools\essai-bac-appli.ps1`, que l'appli garde pour elle, avec les gestes de
`essai-bac-outils.ps1` :

```powershell
function Scenario-Appli {
    $null = Aller 'Ma page'
    $null = Cliquer '^Analyser$'
    Verifier (Finir-Ecran 60) "l'analyse va au bout"
    Capturer 'analyse'
}
```

Un dialogue que la touche Échap doit fermer se juge par `Fermer-ParEchap`, avec ce qui prouve qu'il est
fermé et le nom de son bouton. Si la touche reste sans effet, l'échec compte, le bilan dit où allaient les touches, et le
bouton referme pour que la suite se joue :

```powershell
Fermer-ParEchap 'Échap ferme le dialogue de renommage' { @(Chercher '^Renommer$').Count -eq 0 } '^Annuler$'
```

Envoie les touches par `Appuyer`. Dans une appli au socle v2.23.0 ou plus ancien, un geste d'accessibilité les laisse
parfois à une fenêtre interne de WebView2 : `Appuyer` les rend d'abord à la page, et le bilan le note.

L'essai à blanc joue ce parcours sur ton poste. Les gestes communs n'y touchent à rien ; un geste écrit par toi (créer
un fichier, changer le registre) se met derrière `if (-not $Montrer) { … }`.

## Dépanner l'exe

**Lancer l'exe sans toucher à ton profil.** `.\tools\essai-profil.ps1 -Exe <exe> -Secrets <noms>` le lance dans un
profil jetable, avec de fausses clés à la place de celles du coffre de Windows. Une appli sans secret passe
`-Secrets @()`. L'appli installée peut rester ouverte pendant l'essai, à partir du socle v2.20.0.

**Essayer sans rien afficher.** `.\tools\essai-sourdine.ps1 -Commande '<ligne de commande>'` joue n'importe quel essai sur
un bureau de Windows à part, invisible : ni fenêtre, ni clavier pris, pendant que tu fais autre chose. À la fin, il ferme
ce que l'essai a laissé ouvert, et le dit. Le menu de l'icône de notification et les durées lues dans la fenêtre s'essaient
quand même à l'écran : son aide dit pourquoi.

**L'appli se ferme sans rien dire.** L'exe est compilé avec `panic = "abort"`. Depuis le socle v2.5.0, une panique
laisse une ligne « plantage » au journal (message et endroit du code) et une boîte de Windows. Pour une version plus
ancienne, ou pour la trace complète, lance l'exe en gardant sa sortie d'erreur :

```powershell
$env:RUST_BACKTRACE = '1'
$nom = (git remote get-url origin) -replace '^.*/|\.git$'   # le nom du dépôt est celui de l'appli
$exe = "$env:USERPROFILE\.$nom\programme\$nom.exe"
Start-Process -FilePath $exe -RedirectStandardError "$env:TEMP\aria-panique.txt"
```

Refais le geste qui ferme l'appli, puis lis `$env:TEMP\aria-panique.txt`. Une appli élevée en permanence s'installe dans
`$env:ProgramFiles\$nom\` : donne à `$exe` ce dossier-là.

**Rejouer une commande sans cliquer.** Un exe compilé en débogage a les outils de développement de WebView2, que l'exe
livré n'a pas. Une fois l'interface compilée (`.\build.ps1` le fait), lance-le dans un profil jetable :

```powershell
cargo build --locked -p aria-appli --features custom-protocol
$nom = (git remote get-url origin) -replace '^.*/|\.git$'
.\tools\essai-profil.ps1 -Exe .\target\debug\aria-appli.exe -Nom $nom -Secrets @() -Secondes 0
```

Dans la fenêtre principale, Ctrl+Maj+I ouvre la console, où une commande se lance par
`window.__TAURI_INTERNALS__.invoke('nom_de_commande', { … })`. Essaie d'abord une commande qui ne fait que lire. Le port
de débogage ne s'ouvre plus de l'extérieur : les versions récentes de WebView2 (vu avec la 159) ignorent la variable
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`.

**Un build qui casse alors que les tests passent.** `cargo test` et `clippy --all-targets` ajoutent les
dev-dépendances, dont les fonctions s'additionnent à celles du code livré. `tester.ps1` lance aussi `cargo check`
sans les tests ; en cas de doute, `.\build.ps1` tranche.

## Une pull request par sujet

- Jamais de commit direct sur `main` : une branche courte depuis `main` à jour, puis une pull request.
- Une pull request ne traite qu'un sujet ; un bug trouvé en chemin devient une issue. Un projet (un lot de points
  validé d'avance) compte pour un sujet : une branche `projet/<sujet>`, une seule pull request à la fin, avec le label
  du changement le plus fort.
- Branches : `feat/…`, `fix/…`, `docs/…`, `ci/…`, `deps/…`, `securite/…`, `release/…`, `projet/…`.
- Titre « Sujet : détail » ; le corps dit quoi, pourquoi, la preuve (tests lancés, sortie utile) et ce qui n'a pas pu
  être vérifié. Une issue réglée se lie par `Closes #n`.
- Un label par pull request, qui la range dans les notes de version :

  | Label | Pour |
  | --- | --- |
  | `feat` | une fonction nouvelle |
  | `fix` | une correction |
  | `deps` | une dépendance |
  | `docs` | la documentation |
  | `ci` | la CI, les workflows, les outils du dépôt |
  | `securite` | la sécurité |

- Rien de secret, ni d'adresse personnelle, ni de chemin propre à un poste dans un commit : le dépôt est public.

## Fusion

- `main` est protégée : pull request obligatoire, check `tests` exigé, alertes CodeQL de sévérité élevée bloquantes.
- Une pull request se fusionne en « squash », seulement sur une CI verte.
- `.\tools\fusionner.ps1 -Pr N` le fait : il attend les checks, fusionne la tête que tu as acceptée et aucune autre,
  puis remet le poste au propre. Il refuse une pull request que ses checks ne prouvent pas ; `-Montrer` donne le plan
  seul.
- Une modification fusionnée qui casse quelque chose se défait par une nouvelle pull request (`git revert`), jamais en
  réécrivant `main`.

## Versions

La version vit à un seul endroit, lu par `.\tools\version.ps1`, et le tag `vX.Y.Z` lui est égal.

`.\tools\preparer-version.ps1 -Version X.Y.Z` prépare les fichiers de l'étape 1 (`-Montrer` les liste sans rien
écrire) ; il reste à relire les notes et à supprimer le commentaire du modèle. Pour une version d'essai
(`X.Y.Z-essai.N`), il ne touche pas au CHANGELOG : les lignes restent dans « Non publié » jusqu'à la version publiée.

1. Une pull request monte la version et ajoute les notes `docs/releases/vX.Y.Z.md` (à partir de
   `.github/release-notes.md`), complètes, avec « décompresse d'abord le zip » ; s'il y a un `Cargo.lock`,
   `.\tools\licences-rust.ps1` régénère la liste des crates de `LICENCES-TIERS.txt`. Une appli qui n'a pas ce script la
   régénère avec sa propre commande de licences : la préparation le rappelle, sans la lancer. Les versions de
   l'interface et de Rust que ce fichier cite sont corrigées par `.\tools\licences-versions.ps1 -Corriger`, que la
   préparation lance.
2. `.\tools\verifier-release.ps1 -Tag vX.Y.Z` vérifie les notes, la fiche et les licences.
3. Le tag `vX.Y.Z`, posé sur le commit de fusion dans `main`, déclenche `release.yml` : tests, exe, zip, empreinte,
   attestation de provenance, puis une release en **brouillon**. Aucun workflow ne publie.
4. `.\tools\publier.ps1 -Version X.Y.Z -Publier -Prerelease` publie d'abord en prerelease, pour essayer la version sans
   l'annoncer : l'appli ne lit que la dernière version publiée hors prerelease.
5. La recette (`docs/RECETTE.md`) cochée, la même commande sans `-Prerelease` la passe en version courante : les
   utilisateurs sont prévenus. Les dernières cases de la recette se jouent juste après.

`.\tools\publier.ps1 -Version X.Y.Z` pose le tag après ses contrôles et suit les runs ; si le réseau coupe le suivi,
`-Suivre` le reprend sans toucher au tag. Il dit combien de commits sont venus depuis le dernier essai (à blanc, ou
version d'essai) : le tag les ferait sortir sans que personne les ait essayés. `-Commit <sha>`, que `-WhatIf` donne,
refuse le tag si une pull request a été fusionnée depuis tes contrôles.

Avec `-Publier`, il contrôle la release avant d'y toucher, aux étapes 4 et 5 : empreintes, attestation, contenu du zip
et manifeste de l'exe ; avec `-Secrets`, il lance aussi l'exe dans un profil jetable. Ajoute `-WhatIf` pour les
contrôles seuls. Sans `-Prerelease`, un brouillon devient courant tout de suite. Une appli qui livre exprès un fichier
hors de `fichiers.txt` (ou dans un sous-dossier) le déclare dans `tools\zip-en-plus.txt`, un chemin par ligne depuis le
dossier du zip : le contrôle l'accepte, sans l'extraire. Une appli dont une ancienne version ne sait lire qu'un zip à
plat, sans dossier, le déclare dans `tools\zip-a-plat.txt`, en y écrivant pourquoi : `empaqueter.ps1` donne cette forme
au zip, et le contrôle l'exige.

Essai à blanc, sans tag : `gh workflow run Release --ref main` construit le zip et liste ce qui manque encore.

### Retour arrière

Les tags `v*` sont verrouillés : ils ne se suppriment ni ne se déplacent.

- **Tag poussé par erreur, release encore en brouillon** : supprime le brouillon (`gh release delete vX.Y.Z`, sans
  toucher au tag). Le numéro est perdu : la version suivante prend le numéro d'après.
- **Version publiée avec un défaut** : publie une version corrective `vX.Y.(Z+1)` ; une version publiée ne change
  plus, et on ne réutilise jamais un numéro.

## Signaler

- Un bug : le formulaire d'issue, avec le diagnostic de l'appli (page Journal, « Exporter le diagnostic »).
- Une faille de sécurité : jamais en issue publique ; voir [SECURITY.md](SECURITY.md).
