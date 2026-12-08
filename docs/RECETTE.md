# Recette d'une version

La liste à cocher sur la prerelease, avant de la rendre version courante. Copie-la dans une issue « Recette
vX.Y.Z » et coche au fur et à mesure ; une case qui ne se coche pas bloque la publication, ou se dit dans les notes
de la version.

Fais-la de préférence sur un Windows neuf, sans outils de développement : Windows Sandbox (Windows Pro) ou une machine
virtuelle.

## Téléchargement

- [ ] Le zip se télécharge depuis la prerelease, et son SHA-256 correspond au fichier `.sha256` joint.
- [ ] `gh attestation verify <zip> --repo <propriétaire>/<dépôt>` réussit.
- [ ] Les notes de la version disent « décompresse d'abord le zip », les limites, et l'avertissement SmartScreen tant
  que l'exe n'est pas signé.

## Installation

- [ ] Lancé depuis l'aperçu du zip dans l'Explorateur, l'exe demande de décompresser d'abord et ne s'installe pas.
- [ ] Zip décompressé : l'exe propose de s'installer ; refusé, l'appli se ferme.
- [ ] Installation acceptée : la fenêtre se ferme, l'appli se relance depuis `programme\` ; le raccourci du Bureau
  n'existe que si la case a été cochée.
- [ ] Un raccourci du même nom qui pointe ailleurs est laissé tel quel.
- [ ] L'assistant de premier lancement se déroule jusqu'au bout, et se rouvre depuis les Paramètres.

## Promesse

- [ ] Le critère de réussite de la fiche (ou l'objectif de la version) se vérifie, sur des données réelles.
- [ ] Une tâche longue montre sa progression et s'annule ; la fenêtre ne fige pas. Dans une appli fraîchement créée :
  Accueil, « Lancer une tâche de 10 s », changer de page pendant qu'elle tourne, revenir, « Annuler » ; le Journal
  dit à quel pas elle s'est arrêtée.

## Connexions sortantes

Les tests de l'appli passent souvent par un faux client : ils ne jouent ni le TLS, ni le proxy, ni les réponses réelles
du service. Une connexion jamais essayée en vrai peut fermer l'appli à son premier usage (Aria Vault 0.9.0, demande
de certificat).

- [ ] Chaque connexion sortante de la fiche projet est essayée en vrai, depuis l'exe de la prerelease, sur le service
  réel ou son environnement de test : une requête qui aboutit.
- [ ] Pour chacune, une erreur provoquée (jeton faux, réseau coupé) se dit dans la ligne d'état et au journal, sans
  fermer l'appli et sans afficher de secret.
- [ ] À la fin de la recette, le Journal n'a aucune ligne « plantage ».

## Budget

Les valeurs de la ligne « Budget » de la fiche projet, relevées sur la prerelease. La taille de l'exe vient déjà de
`BUILDINFO.txt`.

- [ ] Mémoire au repos : l'appli lancée, sur l'Accueil, sans tâche en cours et sans y toucher pendant deux minutes ; la
  mémoire de l'appli, processus WebView2 compris, relevée dans le Gestionnaire des tâches, est sous le budget de la
  fiche.
- [ ] Délai d'ouverture : du double clic sur l'exe à la fenêtre utilisable (l'Accueil affiché, un clic qui répond),
  sur trois lancements ; le plus lent est sous le budget de la fiche.
- [ ] Fenêtre cachée : fond animé actif, la fenêtre réduite puis, pour une appli en arrière-plan, fermée vers la zone
  de notification ; sans tâche en cours, le processeur utilisé par l'appli, processus WebView2 compris, retombe près de
  zéro dans le Gestionnaire des tâches, sauf métier d'arrière-plan annoncé par la fiche.

## Mise à jour

- [ ] Depuis la version courante précédente, réellement installée : la mise à jour est proposée, s'installe et
  garde l'ancienne version dans `sauvegardes\versions\`.
- [ ] Réglages, journal et secrets sont retrouvés après la mise à jour.
- [ ] Une version d'essai (`X.Y.Z-essai.N`) se voit proposer la version publiée `X.Y.Z`, et aucune version publiée ne
  se voit proposer une version d'essai.
- [ ] Pour une appli qui refuse la mise à jour quand elle est occupée (`Appli::empecher_mise_a_jour`) : pendant ce qui
  l'occupe, « Installer la mise à jour » montre sa raison et rien ne change ; une fois fini, la mise à jour s'installe.
- [ ] Pour la première version sur le socle : les données de l'ancienne version sont reprises, l'ancien dossier
  n'a pas changé, et ce qui n'a pas pu être repris est dit.
- [ ] Pour la première version sur le socle, avant de la rendre courante : la mise à jour de l'ancienne version
  l'accepte. Son code, lu au tag de la dernière version publiée, dit ce qu'elle attend de la release : le nom du zip,
  la ligne d'empreinte de l'exe dans les notes, la taille maximale. L'issue de recette note le lien vers ce code et
  ce qu'il attend. Sinon, les installations de l'ancienne version ne verront jamais la nouvelle, sans un mot.
- [ ] Pour la première version sur le socle, après son premier lancement installé : aucune entrée de `Run` ne lance
  encore l'ancien exe (son nom peut différer de celui de l'appli), et aucun processus de l'ancienne version ne tourne
  après une ouverture de session.
- [ ] Pour la première version sur le socle : les Paramètres montrent ce que l'ancienne version a laissé ; « Ranger
  l'ancienne version » le déplace dans `sauvegardes\ancienne-version-<date>\`, l'appli et ses données marchent
  toujours après, et le panneau disparaît.

## Restauration et désinstallation

- [ ] Un réglage changé laisse au journal une ligne qui dit quel champ a changé, et de quoi à quoi.
- [ ] Une sauvegarde se restaure depuis l'interface, après une sauvegarde de l'état actuel ; avant de restaurer, le
  dialogue montre les réglages qui changeraient.
- [ ] « Désinstaller » retire le démarrage avec Windows, le raccourci et `programme\` ; les données restent, et
  l'appli dit où elles sont.
- [ ] « Désinstaller » avec « Supprimer aussi mes données » cochée : une fois l'appli fermée,
  `%USERPROFILE%\.Aria-<Nom>` a disparu, et `%USERPROFILE%\.Aria` est intact.

## Modules en option

Seulement ceux que l'appli active (fiche projet, « Modules en option »).

- [ ] **Fichiers** : les fenêtres « Ouvrir », « Enregistrer » et « Choisir un dossier » de Windows s'ouvrent devant
  l'appli ; un fichier déposé sur la fenêtre arrive ; un fichier réécrit a sa copie dans le Journal ; une case de
  « Fichiers associés » ajoute l'appli à « Ouvrir avec », un double-clic sur un fichier l'ouvre, la désinstallation
  retire l'association.
- [ ] **Notifications** : montrée fenêtre réduite, jamais fenêtre devant ; un clic ramène la fenêtre ; la case des
  Paramètres les coupe ; la désinstallation retire l'inscription.
- [ ] **Raccourcis** : un raccourci marche fenêtre cachée ; « Changer » prend une nouvelle combinaison, « Couper » le
  désactive ; une combinaison déjà prise par un autre programme est signalée, jamais forcée.
- [ ] **Droits administrateur** : chaque opération déclarée demande l'accord de Windows ; refuser ne casse rien ; le
  Journal note chaque essai.
- [ ] **Échanges** : une lecture répond sans accord ; une action ouvre le dialogue, « Refuser » et une minute sans
  réponse refusent ; le port pris au lancement donne un port libre annoncé ; l'annonce disparaît à la fermeture.

## Fenêtre

- [ ] La fenêtre principale s'affiche avec son contenu, jamais vide, et le journal note « interface montée ». Après
  l'ajout ou la montée d'une bibliothèque de l'interface, c'est l'exe qui le vérifie, pas les tests : avec
  `freezePrototype` (`tauri.conf.json`), une bibliothèque qui écrit sur un prototype (`o.toString = …`) échoue au
  chargement et laisse la fenêtre vide, tests et CI verts.
- [ ] La fenêtre se déplace en l'attrapant n'importe où dans la bande du haut, chemin, pastilles et logo du menu
  compris ; un double clic l'agrandit, un autre la rend à sa taille.
- [ ] Réduite au plus petit (900 × 600) puis en plein écran : rien ne déborde, aucune case n'est séparée de son texte,
  aucune rangée de boutons ne se casse, sur l'Accueil, le Journal et les Paramètres.

## Accessibilité

- [ ] Le parcours principal se fait entièrement au clavier, et le focus se voit partout.
- [ ] Windows réglé sur « moins d'animations » : le fond animé devient une image fixe.
- [ ] Le fond animé est le motif de la fiche (ligne « Fond animé »), pas celui du socle ni l'exemple du squelette.

## Modules activés

Seulement ceux que la fiche déclare.

- [ ] Démarrage avec Windows : la case suit l'état réel ; `--silencieux` démarre l'appli dans l'icône de notification.
- [ ] Icône de notification : elle passe pleine, avec une ligne dans le bloc « État » de son menu, quand le métier de
  l'appli tourne, et redevient délavée quand il s'arrête ; chaque ligne propre à l'appli dans son menu fait ce qu'elle
  dit, et une ligne pas encore possible est grisée.
- [ ] Moteur local : le moteur démarre, répond, et une mise à jour hors de la plage acceptée n'est pas proposée.
- [ ] Notifications : elles se coupent dans les réglages.
- [ ] Raccourcis globaux : un conflit avec un autre programme est signalé.
- [ ] Fichiers : un fichier réécrit a sa copie dans `sauvegardes\` ; une association n'est posée qu'avec accord et
  part à la désinstallation.
