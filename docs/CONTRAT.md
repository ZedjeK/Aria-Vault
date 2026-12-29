# Contrat des applis Aria

Les règles que toute appli de la famille respecte. Ce fichier fait foi : en cas de doute, il passe avant une
préférence de style, et le code, le README et la fiche projet s'y conforment.

Il est le même dans toutes les applis : il fait partie du socle commun (`tools/socle.txt`). Pour le changer, passe
par le dépôt modèle. Les décisions d'où viennent ses règles sont dans `docs/decisions/`, qui fait aussi partie du
socle : une décision propre à une appli va dans `docs/decisions-appli/`, que la montée du socle ne touche pas.

## Principes

1. **Tout en local.** Aucune télémétrie, rien n'est envoyé à l'auteur.
2. **Rien d'autre que l'appli** : chaque appli s'installe d'elle-même dans son dossier, sans installeur, sans
   service et sans droits administrateur, et se désinstalle par son propre bouton (décision 0008).
3. **Rien sans accord, et tout se restaure** : récapitulatif, sauvegarde avant modification, annulation, et un
   bouton « Restaurer » pour chaque sauvegarde. Une restauration ne supprime rien.
4. **Le README ne promet que ce que le code tient** (section « Limites à connaître »), et il décrit la version publiée :
   une fonction fusionnée après la dernière version s'écrit dans « Non publié » du CHANGELOG, et dans le README
   seulement sous la mention « À partir de la version qui suivra la X.Y.Z », retirée quand cette version sort.
5. **Moindre privilège** : pas de droits administrateur si on peut s'en passer.
6. **Français et tutoiement** : interface, README, erreurs, commentaires, commits. Le contenu que l'appli traite peut
   être dans n'importe quelle langue ; son interface reste en français.
7. **Accessible** : tout se fait au clavier, le focus se voit, et le texte garde un contraste d'au moins 4,5 pour 1
   avec son fond.

**Sans dépendance** : l'appli ne demande rien à installer. Seule exception : WebView2 Evergreen, le moteur
d'affichage de Windows, présent d'office sur Windows 11 et sur Windows 10 22H2 à jour. S'il manque, l'appli le dit et
donne le lien de Microsoft. Le runtime Visual C++ est lié dans l'exe, et les tests le vérifient. Rien n'est extrait
dans `%TEMP%` au lancement.

**Plateformes** : Windows 11 ; Windows 10 22H2 tant que WebView2 y reçoit des mises à jour (au moins jusqu'en octobre
2028). En x64 seulement (décision 0010) : sur un PC ARM, l'exe peut tourner par l'émulation de Windows, sans
garantie, et le README le dit.

Toute question de paramétrage se tranche en restant fidèle au contrat ci-dessous.

## Socle partagé

Chaque appli est faite de son métier, posé sur le socle partagé du dépôt modèle (décision 0007) :

| Partie du socle | Ce qu'elle apporte | Comment l'appli la reçoit |
| --- | --- | --- |
| crate `aria-coeur` | ce que toute appli a toujours (ce contrat, sections suivantes), et les modules en option, à activer un par un | dépendance git du dépôt modèle, épinglée par tag, dans `appli/Cargo.toml` |
| paquet `aria-interface` | thème, composants, dialogues, fond animé, assistant de premier lancement | archive `.tgz` jointe à la release du dépôt modèle, à la même version |
| workflows | tests, release, CodeQL, montée du socle | posés par `init.ps1` dans `.github/workflows/` ; Dependabot tient leurs actions à jour |

- L'appli ne recopie ni ne modifie le code du socle. Un correctif du socle passe par le dépôt modèle, puis arrive
  dans chaque appli par la PR de montée.
- La crate et le paquet ont la même version que le dépôt modèle, `X.Y.Z`. Une fonction retirée est d'abord marquée
  dépréciée dans une version mineure, puis retirée dans la version majeure suivante.
- Le workflow « Monter le socle » ouvre chaque semaine une seule PR qui monte la crate et le paquet ensemble, à la
  dernière version publiée du dépôt modèle. La même PR reprend les fichiers du socle commun (`tools/socle.txt`) tels
  qu'au tag de cette version ; les workflows n'en font pas partie (décision 0021). La CI de l'appli la teste comme
  toute PR.

## Fiche projet

Chaque appli a sa fiche, `docs/FICHE.md` : ce qu'elle a de propre. Tu la lis avant toute modification et tu la
tiens à jour quand l'appli change.

- **Identité** : nom, promesse, symbole de la cartouche, fond animé (motif, ce qui est aléatoire, nombre par défaut).
- **Technique** : version du socle, modules en option activés, droits administrateur, moteurs et modèles utilisés,
  port local d'un service (s'il y en a un).
- **Données** : données de l'utilisateur et données secrètes, écritures hors du dossier de données (dont le raccourci
  du Bureau), données reprises d'une ancienne version.
- **Ouverture** : connexions sortantes (liste complète, destination par destination), composants tiers embarqués.
- **Réussite** : critère mesurable de réussite de la v0.1.
- **Cap** : objectif de la prochaine version, non-objectifs, plateformes, budget (taille de l'exe, mémoire au repos,
  délai d'ouverture). La taille de l'exe est relevée dans `BUILDINFO.txt` à chaque zip ; un budget dépassé se dit
  dans les notes de la version.

Les lignes « à renseigner » se complètent **avant la première ligne de code**.

## Contrat de comportement

Tout ce qui suit est fourni par le socle : l'appli l'active ou le règle, elle ne le réécrit pas.

### Données et secrets

- **Dossier de données** : données, réglages, journal, sauvegardes, cache de l'interface, tout dans
  `%USERPROFILE%\.Aria-<Nom>`. Rien dans `%APPDATA%`, `%LOCALAPPDATA%` ni `%TEMP%`.
- **Dossier commun** : les modèles et les moteurs locaux partagés vivent dans `%USERPROFILE%\.Aria` (décision 0009),
  et rien d'autre : ni réglage, ni secret, ni donnée personnelle. L'utilisateur peut le placer sur un autre disque,
  une fois, pour toute la famille.
- **Hors de ces dossiers**, l'appli n'écrit que ce que sa fiche projet annonce : l'entrée de démarrage automatique,
  le raccourci du Bureau, et ce qui fait son travail, toujours avec accord et sauvegarde préalable.
- **Fichiers du dossier** :

  | Fichier | Contenu |
  | --- | --- |
  | `reglages.json` | les réglages, avec le numéro de leur format |
  | `journal.json` | les 500 dernières opérations |
  | `recents.json` | les derniers fichiers et dossiers ouverts, pour une appli à documents qui les garde (module `fichiers`) |
  | `windows-origine.json` | les réglages de Windows changés par l'appli, tels qu'ils étaient, tant qu'ils ne sont pas rendus (module `reglages-windows`) |
  | `sauvegardes\` | les sauvegardes ; `sauvegardes\versions\` garde la version précédente du programme |
  | `secrets\` | les secrets, chiffrés par DPAPI, un fichier par secret (si l'appli en garde) |
  | `cache\` | le cache de l'interface |
  | `programme\` | l'appli installée |

- **Réglages** : `reglages.json` porte le numéro de son format, et chaque changement de format a sa migration. La
  lecture est tolérante, champ par champ : un champ illisible reprend sa valeur par défaut, sans effacer les autres.
  Avant de réécrire un fichier qui ne se relisait pas tel quel, ou sans numéro de format, l'appli le sauvegarde et le
  note au journal.
- **Restauration** : chaque sauvegarde se restaure depuis l'interface. Une restauration commence par sauvegarder
  l'état actuel, puis remet l'ancien ; elle ne supprime rien. Une appli dont les fichiers portent un numéro dit au
  socle comment lire leur titre (`Appli::titre_de_sauvegarde`) : la liste le montre à côté de la copie, et il ne va ni
  au journal ni dans le diagnostic.
- **Secrets** (jetons, mots de passe, clés) : jamais en clair dans `reglages.json`, le journal ni les sauvegardes. Au
  minimum, ils sont chiffrés par la protection des données de Windows (DPAPI), liée au compte de l'utilisateur, avec
  une entropie propre à l'appli, et restent dans le dossier de données. Le README dit contre quoi cette protection ne
  joue pas : un programme lancé sous le même compte. Un secret chiffré ne se relit pas sur un autre PC ni après une
  réinstallation de Windows : l'appli le redemande alors, sans planter. L'entropie vient du nom de l'appli : rien
  ne se chiffre avant que l'appli ait défini son identité (`identite::definir`, fait par `fenetre::lancer`). Un
  outil en ligne de commande de l'appli qui touche aux secrets la définit d'abord.
- **Reprise des données** : la première version d'une appli sur le socle reprend les données de son ancienne version
  (autre dossier, autre format). Elle copie avant de reprendre, ne modifie jamais l'ancien dossier, et dit ce qu'elle
  n'a pas pu reprendre. Une appli qui garde son dossier `.Aria-<Nom>` reprend sur place : la copie laisse de côté
  `sauvegardes\`, `cache\` et `programme\`. Ce que l'ancienne version laisse ensuite (son exe, ses fichiers, ses
  dossiers ailleurs, ses entrées de démarrage) se range depuis les Paramètres, avec l'accord de l'utilisateur, dans
  `sauvegardes\ancienne-version-<date>\` : rien n'est supprimé, et rien ne se range tant qu'elle tourne. Ce dossier
  s'efface ensuite depuis les Paramètres, par un second accord qui dit ce qui part et que c'est définitif ; jamais de
  lui-même. Une appli élevée en permanence ne l'efface pas : l'utilisateur le fait à la main.
- **Diagnostic** : la page « Journal » a un bouton « Exporter le diagnostic » qui copie dans le presse-papiers la
  version, le build, les versions de Windows et de WebView2, les réglages et les 50 dernières lignes du journal. Aucun
  secret, aucun envoi réseau ; le chemin du profil y devient `%USERPROFILE%`. Le formulaire de bug du dépôt demande ce
  texte. Les lignes du journal y sont recopiées telles qu'écrites : ni le socle ni l'appli n'y écrivent rien qui dise
  quelque chose de l'utilisateur (titre, phrase, nom de fichier choisi, favori). D'un fichier réécrit ou restauré, le
  socle ne note que la date de la copie, qui le fait retrouver dans les sauvegardes de la page « Journal »
  (décision 0022). Quand l'appli déclare ses réglages privés (`Appli::diagnostic_sans_reglages_propres`), le diagnostic
  n'en donne que les noms, le journal aussi. Les lignes plus anciennes qui citent un de ces réglages, ou le chemin d'un
  fichier réécrit ou restauré, sont masquées dans le diagnostic.
- **Plantage** : une erreur interne (une panique) est notée au journal, avec son message et l'endroit du code, puis
  une boîte de Windows la dit avant que l'appli s'arrête : jamais une fermeture sans un mot. Un message de panique ne
  contient pas de secret, comme toute ligne du journal. De même, une fenêtre restée vide (une interface qui ne se
  charge pas) se dit : sans « interface montée » au journal 30 s après l'ouverture de la fenêtre, une ligne
  « plantage » et une boîte de Windows ; les erreurs JavaScript qui suivent vont au journal (cinq par lancement), et
  avec elles ce que la politique de sécurité de la fenêtre refuse d'afficher.

### Lancement et présence

- **Instance unique** : relancer l'exe ramène la fenêtre existante ; `Aria-<Nom>.exe --quitter` la ferme comme
  « Quitter », et s'arrête seul sans fenêtre quand l'appli n'est pas ouverte.
- **Assistant de premier lancement** : au premier lancement après l'installation, un assistant à étapes présente
  l'appli et règle l'essentiel. Il se rouvre depuis les Paramètres. Une appli qui a besoin d'un assistant à elle (installer un
  moteur, par exemple) le remplace : un seul s'ouvre au premier lancement.
- **Tâches longues** : une opération qui peut durer montre sa progression, s'annule, et ne fige jamais la fenêtre.
  Celle qui ne sait pas s'arrêter en route ne propose pas « Annuler ». Son état apparaît dans les pastilles du haut de
  la page, et dans l'icône de notification si l'appli en a une.

### Sobriété

Mesurer avant de régler ; rien ne travaille pour l'affichage quand personne ne regarde (décision 0015).

- **Fenêtre cachée** : ce qui ne sert qu'à l'affichage (animation, interrogation, rendu) s'arrête, dans l'interface
  comme dans le cœur. Les tâches demandées par l'utilisateur, et le métier d'une appli qui travaille en arrière-plan,
  continuent. L'arrêt se vérifie sur l'exe (recette, « Budget »), il ne se suppose pas.
- **Événements plutôt que boucle** : l'appli s'abonne à la source (fichier, réseau, fenêtre) au lieu de la relire à
  intervalle fixe. Une relecture périodique ne sert que si la source n'annonce rien, à l'intervalle le plus long qui
  suffit. Un flux dense vers l'interface passe par un canal (`Channel` de Tauri), pas par une rafale d'événements.
- **Écritures groupées** : une donnée qui change sans cesse ne s'écrit pas à chaque changement.
- **Un réglage de performance** se mesure avant et après, un à la fois, sur une charge réaliste. Un gain non mesuré ne
  se livre pas.
- **README** : « léger » ou « rapide » ne s'écrit qu'avec la mesure à l'appui (principe 4).

### Installation et mises à jour

- **Installation** (décision 0008) :
  - **Proposition** : lancé hors de son dossier (zip décompressé), l'exe propose de s'installer. S'il est refusé,
    l'appli se ferme. Il n'y a ni lancement sans installation, ni option `--portable`.
  - **Installer** range l'exe, ce qu'il livre à côté de lui (`fichiers.txt`) et les licences dans
    `%USERPROFILE%\.Aria-<Nom>\programme`, garde la version précédente, puis relance depuis là. Une version que le socle
    n'a pas installée (l'ancienne d'une refonte, sans `fichiers.txt`) part entière dans `programme.precedent\`, sans rien
    supprimer. Une appli élevée en
    permanence s'installe dans `%ProgramFiles%\Aria-<Nom>` (décision 0017), qui reçoit aussi la version précédente et
    le téléchargement des mises à jour. Son interface tourne sans droits : installer, mettre à jour et désinstaller
    passent par une copie élevée de l'exe, avec l'accord de Windows (décision 0018).
  - **Raccourci** : une case « Créer un raccourci sur le Bureau », décochée d'office : Bureau de l'utilisateur
    seulement, jamais le Bureau public, cible stable d'une version à l'autre. Un raccourci déjà présent est proposé en
    mise à jour s'il pointe vers l'appli, et laissé tel quel sinon : il n'est jamais remplacé en silence.
  - **Droits du dossier** : une appli qui tourne élevée vérifie, avant de copier et à son lancement, que son dossier
    d'installation n'est modifiable que par le système, les administrateurs et TrustedInstaller, propriétaire compris,
    et refuse de travailler élevée sinon : on ne lance pas un exe élevé depuis un dossier qu'un programme sans droits
    peut modifier. Un dossier du profil ne convient pas, même verrouillé : un programme sans droits élevés peut le
    renommer depuis son parent et prendre sa place (décision 0017). Le dossier des données reste dans le profil :
    l'appli le traite comme non fiable. Une appli lancée avec les droits de l'utilisateur ne fait pas ce
    contrôle : elle n'a pas de droits élevés à protéger.
  - **Ce qu'une appli élevée refuse en plus** : les réglages de WebView2 posés dans l'environnement
    (`WEBVIEW2_*`), et les jonctions créées sans les droits administrateur, qui détourneraient ses écritures ou ses
    effacements hors de son dossier de données (sur un Windows qui sait le refuser ; sinon le journal le dit).
  - **Marque Internet** : les fichiers installés n'héritent pas de la marque « téléchargé depuis Internet » :
    l'utilisateur a lancé l'exe et accepté l'installation.
  - **Fin de l'installation** : la fenêtre se ferme d'elle-même une fois la copie finie, et l'appli se relance depuis
    son dossier. L'installation est testée automatiquement par la CI, et par un vrai clic avant la release.
  - **Décompresser d'abord** : le zip se décompresse en entier (clic droit, « Extraire tout ») avant de lancer l'exe.
    Lancé depuis l'aperçu du zip de l'Explorateur, l'exe ne s'installe pas : il demande de décompresser d'abord. Le
    README et les notes de chaque version le disent en toutes lettres (« décompresse d'abord le zip »).
- **Mises à jour** : lire `releases/latest` du dépôt de l'appli (au lancement, puis une fois par jour pour une appli qui
  reste en fond, si le réglage le permet, décision 0025 ; ou par « Vérifier maintenant » dans les Paramètres), proposer,
  ne télécharger que depuis cette release sur `github.com` en HTTPS, vérifier la taille (plafonnée) et le SHA-256,
  plafonner aussi la taille décompressée, garder l'ancienne version, ne rien installer sans accord. Une recherche qui
  échoue d'elle-même se note au journal, sans rien montrer ; en fond, elle se refait l'heure suivante, et une série
  d'échecs n'y laisse qu'une ligne. Une version d'essai (`X.Y.Z-essai.N`) se voit proposer la version publiée qu'elle
  prépare, et jamais une autre version d'essai. Une appli occupée (une partie, un calcul) peut refuser de se mettre à
  jour : le socle lui demande avant le téléchargement, puis juste avant d'installer (`Appli::empecher_mise_a_jour`), et
  le dialogue montre sa raison. Elles remplacent l'exe dans `programme\`. L'empreinte prouve que le téléchargement est
  intact, pas d'où il vient : la provenance repose sur le compte de l'auteur, les releases immuables et l'attestation
  jointe, et le README le dit dans « Limites à connaître ».
- **Désinstallation** : un bouton « Désinstaller » dans les Paramètres retire tout ce que l'appli a écrit hors de
  son dossier de données (démarrage automatique, raccourci du Bureau s'il pointe vers elle, association de fichiers
  qu'elle a posée, et ce que l'appli a posé d'autre, qu'elle déclare par `Appli::a_la_desinstallation`), puis
  supprime `programme\` une fois l'appli fermée ; une appli élevée en permanence retire son
  dossier de `%ProgramFiles%` en entier, sans passer par une copie de l'exe dans le profil. Les données restent, et l'appli dit où elles
  sont. Une case « Supprimer aussi mes données », décochée d'office, dit ce qui part (réglages, journal, sauvegardes,
  secrets, et ce que l'appli range d'autre dans ce dossier, qu'elle déclare par `Appli::contenu_des_donnees`) et que cela ne se récupère pas ; cochée, la copie de fin efface tout `%USERPROFILE%\.Aria-<Nom>` une fois
  l'appli fermée, elle comprise. Le dossier commun `%USERPROFILE%\.Aria` n'est jamais touché. Une appli dont le
  dossier de données garde ce qui n'est pas à elle seule (une ancienne version reprise sur place, des modèles lourds)
  déclare les dossiers que l'effacement garde (`Appli::garder_a_l_effacement`, ou `Appli::garder_selon` quand ils
  dépendent des réglages) : le dialogue les nomme quand la case est cochée, et ils restent avec le journal de la
  désinstallation. Si elle ne peut pas les distinguer sans risque, elle refuse l'effacement et dit pourquoi.

### Modules en option

Chaque module s'active dans `appli/Cargo.toml` (fonction de la crate `aria-coeur`), sauf le démarrage avec Windows
et l'icône, que donne `en_fond` dans l'identité de l'appli, et se déclare dans la fiche. Les modules passent par
l'API de Windows, sans greffon Tauri (décision 0011). Les modules disponibles sont
dans `socle/LISEZ-MOI.md` du dépôt modèle.

| Module | Règles |
| --- | --- |
| Démarrage avec Windows | désactivé par défaut ; case dans les réglages et dans le menu de l'icône ; lancement avec `--silencieux` ; état relu du système, et compté seulement si l'entrée lance cet exe ; l'exe installé reprend à son lancement une entrée qui lance un autre exe (copie d'avant l'installation, ancienne version), noté au journal ; une appli dont le service doit reprendre à l'ouverture de session (`Appli::demarrage_attendu`) le signale en orange dans son icône tant que la case est décochée |
| Icône de notification | avec le démarrage avec Windows : Ouvrir, Démarrer avec Windows, Quitter (voir « Icône et menu ») |
| Moteur local (décision 0009) | moteurs dans le dossier commun, une version par dossier ; l'appli déclare la plage de versions qu'elle accepte ; une mise à jour n'est proposée que dans cette plage ; essai après mise à jour, retour à la version précédente s'il échoue ; un moteur ou un modèle ne s'efface que sur demande, après avoir dit quelles applis s'en servent |
| Téléchargement vérifié | source épinglée et annoncée dans la fiche, HTTPS, taille et SHA-256 contrôlés avant usage, reprise d'un téléchargement coupé ; d'une source à compte, le jeton de l'utilisateur (gardé dans `secrets\`) ne part que vers l'hôte déclaré avec lui, jamais vers l'adresse d'une redirection ailleurs, et n'apparaît ni dans un message ni au journal |
| Partage de la carte graphique | l'appli qui charge un modèle déclare ce qu'elle occupe dans le dossier commun, et avertit quand une autre appli occupe déjà la mémoire vidéo |
| Liens | une page web s'ouvre dans le navigateur de l'utilisateur, jamais dans la fenêtre de l'appli ; en HTTPS seulement, vers un hôte déclaré par l'appli (`Appli::liens`) et annoncé dans « Connexions sortantes » de la fiche ; l'adresse venue de l'interface est vérifiée en entier (ni identifiant, ni port, ni caractère suspect) ; le journal note l'hôte, pas l'adresse |
| Notifications | notifications de Windows, désactivables dans les réglages (`notifications`) ; une notification par événement que l'utilisateur doit voir, jamais pour attirer l'attention, et aucune quand la fenêtre est devant ; sans son ; un clic ramène la fenêtre ; l'inscription auprès de Windows (`HKCU\Software\Classes\AppUserModelId\Aria.<Nom>`) est retirée à la désinstallation |
| Raccourcis clavier globaux | déclarés par l'appli, modifiables et désactivables dans les Paramètres (`raccourcis` dans `reglages.json`) ; avec Ctrl, Alt ou Win, jamais une touche de frappe seule ; un conflit avec un autre programme ou dans l'appli est signalé, jamais forcé ; rien ne reste dans Windows une fois l'appli fermée |
| Fichiers et dossiers | fenêtres « Ouvrir », « Enregistrer » et « Choisir un dossier » de Windows, glisser-déposer ; l'appli ne lit ou n'écrit un fichier de l'utilisateur que s'il l'a désigné (fenêtre, dépôt, ouverture depuis l'Explorateur) ; un fichier réécrit est copié avant dans `sauvegardes\` ; une appli qui réécrit souvent le même fichier (un éditeur) peut ne garder que ses copies les plus récentes, et sa fiche dit combien : c'est la seule suppression de copies ; une association de type de fichier seulement avec accord, dans `HKCU\Software\Classes`, jamais à la place d'une autre appli, retirée à la désinstallation |
| Corbeille (décision 0023) | l'appli montre ce qui va partir et attend l'accord de l'utilisateur, puis dit ce qui est resté et pourquoi ; ce que la corbeille de Windows ne garderait pas (coupée, pleine, élément trop gros, clé USB, dossier réseau, fichier resté en ligne) est refusé et reste à sa place ; l'appli dit que la place n'est rendue qu'une fois la corbeille vidée, ce que l'utilisateur fait dans Windows ; le journal note des nombres, jamais un nom |
| Échanges entre applis | sur la boucle locale seulement, avec un jeton (voir « Service local ») ; port fixe noté dans `docs/PORTS.md`, port libre s'il est pris ; port et jeton annoncés dans `%USERPROFILE%\.Aria\echanges\<Nom>.json`, retirés à la fermeture ; `POST` seulement, aucun `Origin` accepté ; en lecture par défaut ; une action qui modifie passe par l'accord de l'utilisateur dans l'appli, refusée sans réponse en une minute, et notée au journal |
| Droits administrateur | seulement si la fiche le dit, et pour la seule opération qui l'exige (voir « Réseau et droits ») : une opération déclarée dans le code, nommée dans la fiche, lancée seule par une copie élevée de l'exe après l'accord de Windows (UAC) ; aucune élévation si l'exe a changé depuis le lancement ou si un `.dll` est posé à côté (seule exception : une bibliothèque qu'une appli élevée en permanence déclare par son nom et son empreinte, décision 0020) ; chaque essai est noté au journal. Si la fiche dit « en permanence » : l'appli s'installe dans `%ProgramFiles%\Aria-<Nom>`, son interface tourne sans droits et un processus élevé qui vit avec elle fait les seules opérations d'une liste fermée, déclarées dans le code et nommées dans la fiche ; chacune reste sans danger quel que soit le demandeur ; chaque demande est notée au journal, une simple lecture ne l'est pas (décisions 0017 à 0020) |
| Réglages de Windows à rendre | pour ce que l'appli change dans Windows et promet de remettre comme avant, nommé dans la fiche ; la valeur d'origine est gardée avant le changement et oubliée seulement une fois Windows relu ; elle est rendue quand l'appli n'en a plus besoin, à la désinstallation, et au lancement qui suit un arrêt brutal ; un réglage que l'utilisateur ou un autre programme a changé depuis n'est pas touché ; une appli élevée garde ces valeurs dans un dossier réservé aux administrateurs |

### Réseau et droits

- **Réseau local** : la boucle locale seulement, `127.0.0.1`, et `::1` si l'appli en a besoin ; jamais `0.0.0.0` ni
  `::`. L'interface de l'appli est sa fenêtre : elle ne s'ouvre pas dans le navigateur.
- **Connexions sortantes** : vers Internet, en HTTPS, par le client du socle (`aria_coeur::http`), qui prend le
  TLS, les certificats et le proxy de Windows. Un service de la boucle locale en HTTP (un moteur local) part de la
  même configuration, HTTPS seulement levé pour lui. Aucun autre client HTTP dans l'appli.
- **Service local** (échanges entre applis, complément d'un autre logiciel) :
  - refuse toute requête dont l'en-tête `Host` n'est pas `127.0.0.1:<port>`, `localhost:<port>` (ou `[::1]:<port>`
    s'il écoute sur `::1`) ;
  - refuse toute requête dont l'`Origin`, quand il est présent, n'est pas le sien ;
  - ne fait passer aucune action par un GET, n'ouvre aucun CORS ;
  - exige à chaque requête un jeton tiré au hasard à chaque lancement.

  Ports déjà pris : `docs/PORTS.md` du dépôt modèle.
- **Droits administrateur** : seulement si la fiche projet le dit, et autant que possible pour la seule opération qui
  l'exige. Une appli élevée traite son dossier de données comme une entrée non fiable : elle n'y charge ni code ni
  commande, et valide ce qu'elle y lit. Elle ne lance aucun moteur depuis le dossier commun : elle garde ses moteurs
  dans son propre dossier protégé.

### Cas particuliers

Ce que le socle ne fournit pas, et que l'appli fait elle-même :

- **Appli à extension de navigateur** : l'exe est l'appli. Il range l'extension dans
  `%USERPROFILE%\.Aria-<Nom>\extension` et l'y met à jour.
- **Appli serveur du réseau local** (exception, par exemple un coffre joint par les téléphones) : seulement si la
  fiche projet le dit, en TLS, jamais exposée sur Internet, et son port est noté dans `docs/PORTS.md` du dépôt
  modèle.
- **Signature de code** : Authenticode par SignPath Foundation, appli par appli, une fois l'appli acceptée par la
  fondation ; Windows affiche alors « SignPath Foundation » comme éditeur. Tant qu'une appli n'est pas signée, son
  README et les notes de ses versions expliquent l'avertissement SmartScreen. La politique de signature de chaque
  appli est dans `docs/POLITIQUE-SIGNATURE.md` ; l'étape de signature reste coupée tant que la variable de dépôt
  `SIGNPATH_ACTIF` ne vaut pas `true`.

## Identité visuelle

### Bases

- **Logo** (décision 0016) : le « A » néon glitché de la famille (blanc, cyan, bleu, dans un cadre biseauté),
  le même pour toutes les applis, dans une **cartouche** : en-tête « ARIA », vitrine qui montre le A, pied orange
  avec le symbole et le nom de l'appli. En petit, la **mini-cartouche** : le A, puis le symbole sur une bande orange
  pleine.
- **Sources du logo** : `docs/logo.svg`, le A de la famille, qui ne se modifie pas (socle commun), et
  `docs/symbole.svg`, le symbole de l'appli, seul dessin qui lui est propre. `tools\icone.ps1` en assemble la
  cartouche, la mini-cartouche et l'aperçu GitHub, puis en tire l'icône Windows (7 tailles, de 16 à 256 px, depuis la
  mini-cartouche), `docs/logo.png`, le logo du menu latéral et `docs/apercu-github.png` (à déposer à la main dans les
  réglages du dépôt). Tant que le symbole n'est pas dessiné, la cartouche reste sans, pour qu'un oubli se voie.
- **Polices** : Space Grotesk (interface), IBM Plex Mono (code), embarquées. Jamais Cascadia Mono.
- **Palette** :

  | Rôle | Valeur |
  | --- | --- |
  | fond | `#030812` |
  | panneau | `#06101f` |
  | texte | `#ddebff` |
  | texte secondaire | `#93a8c8` |
  | cyan | `#7df9ff` |
  | bleu | `#5c8bff` |
  | orange | `#ff8a1f` |
  | rouge | `#ff5c7a` |
  | ambre | `#ffd166` |
  | ligne | `#1a2d4d` |

- **Couleurs** (sens) :

  | Couleur | Sens |
  | --- | --- |
  | cyan | actif ou choisi |
  | orange | action principale ou alerte |
  | rouge | erreur |
  | bleu | information |

- **Accessibilité** : le texte et les éléments qui agissent gardent un contraste d'au moins 4,5 pour 1 avec leur
  fond, mesuré par les tests du paquet d'interface ; le focus clavier se voit sur tout ce qui agit ; une couleur
  n'est jamais le seul porteur d'un sens (un mot ou une forme l'accompagne).

### Fond animé

- **Il dit ce que fait l'appli.** Zone principale seulement, jamais sous le menu latéral ; panneaux opaques ; couleurs
  de la palette ; éléments tirés au hasard à chaque passage. Le fond de chaque appli est décrit dans sa fiche projet.
- **Motif** : l'appli le donne à la fenêtre du socle (prop `motif` de `Fenetre`, type `MotifFond`) : une fonction qui
  dessine un élément à un instant donné. Sans lui, des points traversent la zone. Il peut avoir un décor fixe
  (`motif.decor`), dessiné sous les éléments. Les règles du fond (coupé, en pause, vitesse, nombre d'éléments, tirage au
  hasard) restent celles du socle, les mêmes pour tous les motifs.
- **Réglages obligatoires**, enregistrés dans `reglages.json` : `fond.actif`, `fond.vitesse` (lente, normale,
  rapide), `fond.minimum` et `fond.maximum`. Au premier lancement, de 2 à 5 éléments, ou ce que la fiche dit
  (`Appli::fond_par_defaut`).
- **En pause** quand la fenêtre est cachée, réduite ou rangée dans l'icône, sur le signal du cœur (WebView2 ne le dit
  pas à la page), **image fixe** si Windows demande moins d'animations ; **30 images par seconde** au plus.

### Mise en page et formes

- **Référence** : le paquet `aria-interface` du socle (`socle/interface/` dans le dépôt modèle). Une forme ou une
  disposition nouvelle part de ce qu'il a déjà posé, et y entre si une deuxième appli en a besoin.
- **Fenêtre** : sans cadre de Windows ; la barre de titre est celle de l'appli. Toute la bande du haut attrape la
  fenêtre pour la déplacer, sur toute la largeur : barre de titre (chemin et pastilles compris) et bloc du logo en
  haut du menu latéral ; un double clic l'agrandit. Seuls les boutons réduire, agrandir et fermer, en haut à droite,
  restent à part.
- **Taille** : de la plus petite fenêtre (900 × 600) au plein écran, rien ne déborde sur le côté et rien ne se casse :
  le chemin et chaque pastille de la barre de titre tiennent sur une ligne (fenêtre étroite, le détail des pastilles
  passe dans leur infobulle), le texte d'une case reste à côté d'elle, les boutons d'une même ligne restent alignés, la
  phrase d'un bandeau se replie au lieu d'être coupée. Au-delà de 1100 px, les pages restent centrées à cette largeur, sauf une page de travail que
  l'appli déclare large (un éditeur et son aperçu côte à côte), qui va jusqu'à 1760 px, ou pleine (une
  conversation sur un grand écran), qui prend toute la largeur de la zone.
  `npm run rendu`, dans `socle/interface`, le vérifie à cinq tailles, de 900 × 600 à 2560 × 1440.
- **Menu latéral**, à gauche, opaque : la mini-cartouche de l'appli (64 px), ARIA et le nom de
  l'appli en orange ; les pages groupées en familles, chaque famille titrée en cyan avec un filet ; l'entrée active
  marquée d'une barre cyan à gauche ; pour une appli en arrière-plan, « Quitter » en rouge sous un filet ; la version
  en bas. Une appli qui garde une liste de travail sous la main (conversations, documents) la met sous ses familles,
  avec son propre défilement : le menu passe alors à 256 px, et le Journal et les Paramètres descendent en bas, sans
  titre de famille. Une appli qui n'a qu'une page de travail peut la cacher du menu : le Journal et les Paramètres
  ont alors en haut un bouton qui y ramène (« Retour à l'éditeur »).
- **Haut de la zone principale** : le chemin de la page (famille / page) à gauche, l'état en direct à droite (une
  pastille par élément suivi : point de couleur, nom, détail) ; dessous, un bandeau teinté d'orange quand une mise à
  jour est disponible.
- **Décor** : nuit profonde, grille fine, halo bleu au centre et halo orange en bas à droite, sous le fond animé ;
  largeur des pages limitée.
- **Dialogues** : posés sur la page (voile sombre, cadre à coins coupés), pas dans une fenêtre à part, sauf la
  proposition d'installation, qui vient avant la fenêtre de l'appli.
- **Pages de l'appli elle-même** : « Journal » et « Paramètres » (démarrage, installation, mises à jour, affichage,
  assistant) dans leur propre famille, à part du travail de l'appli.
- **Sous-onglets** : en haut de la page, sous son titre.
- **Formes**, une par sens :

  | Forme | Sens |
  | --- | --- |
  | en biais | un bouton qui agit |
  | encoche (coin haut droit coupé) | un sous-onglet ; actif, contour cyan et barre épaisse dessous |
  | carte à onglet | un choix exclusif qui se coche (un seul parmi plusieurs, comme un bouton radio) ; le nom est dans l'onglet, qui se remplit en cyan quand il est choisi. Un choix multiple se fait avec des panneaux à coins coupés munis d'une case |
  | coins coupés | un panneau |

- **Boutons** : même forme, même taille.

  | Style | Usage |
  | --- | --- |
  | plein orange | l'action principale, une seule par page |
  | contour cyan | les actions secondaires |
  | contour discret | annuler ou fermer |

- **Casse du texte des boutons** : les boutons sont en majuscules par la feuille de style. Leur texte s'écrit en casse
  normale dans le code et dans les messages, et ne se met jamais en majuscules à la main.
- **Liseré** : tous les panneaux ont un liseré cyan fin, sans lueur intérieure. Le liseré accentué (épais, titre en
  cyan) marque le panneau sur lequel agit le bouton orange de la page, ou ce qu'il produit. **Un seul par page ;
  aucun sur une page sans bouton orange.**
- **Commentaire d'onglet** : sous les sous-onglets, un encadré bleu « À savoir » donne le commentaire de l'onglet
  actif.
- **Fenêtre de dialogue** (installation, mise à jour, assistant) : fond de l'appli, titre en cyan en haut, encadré
  « À savoir » s'il y a un commentaire, puis les panneaux. La fenêtre elle-même n'est jamais accentuée : le liseré
  accentué va au panneau sur lequel agit le bouton orange. En bas, la ligne d'état, puis les boutons alignés à
  droite, l'orange en dernier ; « Plus tard » ou « Annuler » en contour discret dans cette rangée. Un contenu plus haut
  que la fenêtre défile entre le titre et cette rangée, qui restent en vue. La fenêtre posée sur la page a un cadre à
  coins coupés au liseré fin.
- **Assistant à étapes** : les étapes en encoches, comme les sous-onglets mais non cliquables, avec une coche sur
  celles qui sont faites. L'encadré « À savoir » donne le commentaire de l'étape. Chaque étape a un panneau accentué.
  Le bouton orange va à l'action à faire maintenant (« Installer » tant qu'un élément obligatoire manque), puis
  revient sur « Suivant » ; jamais deux à la fois.
- **Tâche en cours** : une barre de progression dans le panneau de la tâche, avec le bouton « Annuler » en contour
  discret si l'opération sait s'arrêter ; la pastille de la tâche reste cyan tant qu'elle tourne.
- **Écran « en cours »** : en option, à chaque lancement, pour une opération que l'utilisateur attend (décision 0024).
  Au bout d'une seconde, l'appli s'assombrit derrière une carte qui dit ce qui se fait, où ça en est et si le PC est
  modifié ; la barre de titre reste active. « Continuer en arrière-plan », ou Échap, rend l'appli sans rien arrêter.
  Un échec reste avec sa raison jusqu'à « Fermer ». Jamais pour un travail qui tourne pendant que l'utilisateur fait
  autre chose.
- **Mesure pas encore faite** : jauge vide et « à tester », jamais un chiffre supposé.

### Icône et menu

- **Icône de notification** : la mini-cartouche de l'appli. Délavée quand rien n'est actif, pleine quand quelque chose l'est.
  Une seule pastille à la fois, par ordre de priorité :

  | Pastille | Sens |
  | --- | --- |
  | orange | à regarder |
  | cyan | l'appli agit en ce moment |
  | bleue | information, par exemple une mise à jour disponible |

  L'infobulle dit la même chose en une ligne.
- **Menu de l'icône** : un menu Windows aux couleurs de l'appli, en blocs titrés.
  - **Ossature commune** : « Ouvrir » en gras, « État » (du texte, avec un point de couleur), puis en bas « Démarrer
    avec Windows » avec sa case et « Quitter ».
  - **Entre les deux**, les blocs propres à l'appli : « Agir sans ouvrir » et « Aller à » (`Appli::menu_icone`) ;
    une ligne pas encore possible est grisée, jamais cachée.
  - « Voir la mise à jour » n'apparaît que si une version est disponible.
- **Sous-menus** : en volet à côté de leur ligne. Chaque choix a un bouton radio, son nom, un détail, et « EN PLACE »
  sur celui qui tourne.

## Interface commune des dépôts

| Commande | Rôle |
| --- | --- |
| `.\build.ps1` | compile (sortie dans `.work\sortie\`) |
| `.\tools\tester.ps1` | teste |
| `.\tools\version.ps1` | affiche la version |
| `.\tools\preparer-version.ps1 -Version X.Y.Z` | prépare la version : numéro, `Cargo.lock`, licences, notes et CHANGELOG ; rien n'est commité |
| `.\tools\verifier-release.ps1 -Tag vX.Y.Z` | vérifie, avant le tag, les notes, la fiche et les licences (`vX.Y.Z-essai.N` pour une version d'essai) |
| `.\tools\proteger-depot.ps1` | pose et relit les protections GitHub du dépôt |
| `.\tools\nettoyer.ps1` | libère la place des compilations (dossiers `target` de Cargo, `.work\sortie`, `.work\release`, `dist`), avec `-Dossier` pour tous les dépôts Aria-* d'un dossier ; montre la place gagnée et demande l'accord |
| `.\tools\vitrine.ps1` | pose la vitrine GitHub d'après la fiche : description (la promesse), site web (la dernière version), sujets ; signale l'image de partage à poser à la main |

- Les deux premiers **se lancent avant tout commit**.
- `tools\empaqueter.ps1` écrit `fichiers.txt` dans le zip : la liste exacte de ce que livre la version.
- La version vit à un seul endroit ; le tag `vX.Y.Z` doit lui correspondre. Elle est `X.Y.Z`, ou `X.Y.Z-essai.N` pour
  une version d'essai (décision 0014).
- Le job de CI s'appelle `tests` et **ne se renomme jamais** : le ruleset l'exige.
- **À tenir à jour** : `README.md`, `docs/FICHE.md`, `LICENCES-TIERS.txt`, `CHANGELOG.md`, `docs/releases/<tag>.md`.
- **Dépendances Rust** : `cargo deny` (`deny.toml`) passe à chaque test : licences d'une liste explicite, aucune
  faille connue, crates.io et le dépôt modèle pour seules origines. La liste des crates de `LICENCES-TIERS.txt` est
  générée par `.\tools\licences-rust.ps1` (cargo-about), que « Monter le socle » lance aussi à chaque montée ; une autre
  dépendance montée la demande à la main. `verifier-release.ps1` refuse une liste qui ne correspond
  plus à `Cargo.lock`. Il refuse de même une version citée qui n'est plus celle de l'interface ou de Rust ;
  `.\tools\licences-versions.ps1 -Corriger` la corrige, et la préparation d'une version le fait.
- **Licences des composants embarqués** : tout ce que l'exe embarque (crates, paquets npm, polices, données) est sous
  une licence de la liste de `deny.toml`, ou sous la SIL Open Font License pour les polices. Un moteur lancé à part
  (processus séparé, téléchargé, non lié à l'exe) peut avoir une autre licence : la fiche la nomme et
  `LICENCES-TIERS.txt` la reprend.
- **Branches, commits, PR, tags, releases** : voir [CONTRIBUTING.md](../CONTRIBUTING.md), sans exception pour les
  applis.

### Release d'une appli

La chaîne générique (tag, workflow, brouillon, publication) est décrite dans [CONTRIBUTING.md](../CONTRIBUTING.md) ;
voici ce que toute appli y ajoute.

| Point | Règle |
| --- | --- |
| Version | à un seul endroit, lue par `.\tools\version.ps1` ; le tag `vX.Y.Z` lui est égal |
| Notes | `docs/releases/<tag>.md` obligatoire et complet, avec « décompresse d'abord le zip » ; `.\tools\verifier-release.ps1 -Tag vX.Y.Z` vérifie avant le tag les notes, la fiche et les licences |
| Recette | `docs/RECETTE.md`, cochée sur la prerelease avant de la rendre courante |
| `release.yml` | refait le contrôle des notes, refuse un tag dont le commit n'est pas dans la branche par défaut, construit, joint l'empreinte et l'attestation de provenance, s'arrête au brouillon |
| Essai à blanc | `gh workflow run Release --ref main` : build, zip et contrôle des notes, sans publication |
| Zip | un seul dossier, avec `fichiers.txt`, la liste exacte que copient l'installation et les mises à jour ; `publier.ps1` refuse tout écart, sauf ceux que l'appli déclare : un fichier livré en plus par choix, dans `tools\zip-en-plus.txt` ; un zip à plat, sans dossier, dans `tools\zip-a-plat.txt`, qui dit quelle ancienne version ne sait lire que cette forme |
| Fichiers en plus | ce qu'une appli publie à côté de son zip se déclare dans `tools\release-en-plus.txt` et se pose dans `.work\en-plus\` : chacun part avec son `.sha256` et son attestation ; `publier.ps1` refuse un brouillon dont les fichiers joints ne sont pas ceux de la liste |
| Tags `v*` | verrouillés par un ruleset ; un tag poussé par erreur suit le retour arrière décrit dans [CONTRIBUTING.md](../CONTRIBUTING.md) |
| Version d'essai | `X.Y.Z-essai.N`, tag `vX.Y.Z-essai.N` (décision 0014) : mêmes notes (`docs/releases/vX.Y.Z-essai.N.md`) et mêmes contrôles ; `release.yml` la crée en brouillon **et en préversion**, jamais « latest ». Elle se télécharge à la main : aucune version publiée ne la reçoit en mise à jour. Ses nouveautés restent dans « Non publié » du CHANGELOG, qui devient `## X.Y.Z` à la version publiée ; ses notes à elle disent ce qu'elle apporte |
| Publication | annonce la version à tous les utilisateurs (l'appli lit `releases/latest`) : une prerelease d'abord pour tester sans prévenir |
| Protections du dépôt | posées et relues par `.\tools\proteger-depot.ps1`, qui garde un état d'avant daté |

## Interdits

### Réseau et données

- Télémétrie, ou une connexion sortante absente de la fiche projet.
- Écoute ailleurs que sur la boucle locale (`127.0.0.1`, `::1`), hors appli serveur annoncée par sa fiche.
- Un secret en clair dans le dossier de données, le dépôt, un workflow ou un journal.

### Système et droits

- Écriture hors du dossier de données et du dossier commun, ou élévation de droits, absentes de la fiche projet.
- Service Windows laissé en place ; raccourci ou association de fichiers créés sans accord.
- Remplacer un raccourci ou une association qui ne pointe pas vers l'appli.
- Lancer un exe élevé depuis un dossier qu'un programme sans droits peut modifier, ou un moteur depuis le dossier
  commun dans une appli élevée.
- Suppression d'un fichier de l'utilisateur sans copie préalable. La corbeille de Windows en tient lieu par le module
  `corbeille` du socle, et par lui seul : il refuse ce qu'elle effacerait pour de bon (décision 0023).

### Dépôt

- Une promesse dans le README que le code ne tient pas.
- Recopier ou modifier dans une appli le code du socle.
