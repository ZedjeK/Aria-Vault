# Recette d'une version

La liste à cocher sur la prerelease, avant de la rendre version courante ; la première section se coche avant le tag, et
la dernière juste après le passage en version courante. Copie-la dans une issue « Recette vX.Y.Z » et coche au fur et à
mesure ; une case qui ne se coche pas bloque la publication, ou se dit dans les notes de la version.

Fais-la de préférence sur un Windows neuf, sans outils de développement : Windows Sandbox (Windows Pro) ou une machine
virtuelle.

`.\tools\essai-bac.ps1` joue dans Windows Sandbox les cases qui se prouvent seules : installation, réglage gardé, mise à
jour par le zip, désinstallation, clavier et 900 × 600 sur chaque page. Ses contrôles réussis cochent ces cases, photos
regardées ; les autres restent à jouer.

Dans Windows Sandbox, le contrôle intelligent des applications (Smart App Control) peut être actif même si ton poste
l'a coupé, et bloque alors un exe non signé : le script d'essai le coupe, dans le bac seulement. Une recette jouée ainsi
ne prouve rien pour un PC où il est actif.

## Avant le tag

Un tag `vX.Y.Z` ne se déplace plus : une remarque qui arrive après lui coûte un numéro de version.

- [ ] L'auteur a lancé l'exe de cette version et parcouru ses pages avant de poser le tag : celui de l'essai à blanc
  (`gh workflow run Release --ref main`, puis `gh run download <id> -n release -D .work\essai-vX.Y.Z`, un dossier que
  Git ignore), ou une version d'essai `vX.Y.Z-essai.N` (décision 0014). Ses remarques sur l'interface sont corrigées,
  ou notées pour la version suivante.
- [ ] La capture du README (`docs/capture.png`) montre l'écran de cette version s'il a changé ; les données
  personnelles y sont floutées (nom du profil Windows, chemins, comptes), et chaque zone floutée a été relue au zoom.
- [ ] Le README décrit cette version : les mentions « À partir de la version qui suivra la … » qu'elle fait sortir sont
  réécrites au présent.
- [ ] Pour la première version sur le socle : la mise à jour de l'ancienne version acceptera celle-ci. Son code, lu au
  tag de la dernière version publiée, dit ce qu'elle attend de la release : le nom du zip, sa forme (à plat, sans
  dossier, elle se déclare dans `tools\zip-a-plat.txt`), la ligne d'empreinte de l'exe dans les notes, la taille
  maximale. L'issue de recette note le lien vers ce code et ce qu'il attend. Sinon, les installations de l'ancienne
  version ne verront jamais la nouvelle, sans un mot.

## Téléchargement

- [ ] Le zip se télécharge depuis la prerelease, et son SHA-256 correspond au fichier `.sha256` joint.
- [ ] `gh attestation verify <zip> --repo <propriétaire>/<dépôt>` réussit.
- [ ] Les notes de la version disent « décompresse d'abord le zip », les limites, et l'avertissement SmartScreen tant
  que l'exe n'est pas signé.

## Installation

- [ ] Lancé depuis l'aperçu du zip dans l'Explorateur, l'exe demande de décompresser d'abord et ne s'installe pas.
- [ ] Zip décompressé : l'exe propose de s'installer ; refusé, l'appli se ferme.
- [ ] Installation acceptée : la fenêtre se ferme, l'appli se relance depuis `programme\` (pour une appli élevée en
  permanence, depuis son dossier de `Program Files`) ; le raccourci du Bureau n'existe que si la case a été cochée.
- [ ] Un raccourci du même nom qui pointe ailleurs est laissé tel quel.
- [ ] L'assistant de premier lancement se déroule jusqu'au bout, et se rouvre depuis les Paramètres.

## Promesse

- [ ] Le critère de réussite de la fiche (ou l'objectif de la version) se vérifie, sur des données réelles.
- [ ] Une tâche longue montre sa progression et s'annule ; la fenêtre ne fige pas. Lance la plus longue de l'appli,
  change de page pendant qu'elle tourne, reviens, « Annuler » ; le Journal dit à quel pas elle s'est arrêtée.
- [ ] Écran « en cours », si l'appli s'en sert : une opération qui dure couvre l'appli au bout d'une seconde ; la
  fenêtre se réduit et se déplace toujours ; Échap rend l'appli et l'opération va au bout ; un échec reste jusqu'à
  « Fermer ».

## Connexions sortantes

Les tests de l'appli passent souvent par un faux client : ils ne jouent ni le TLS, ni le proxy, ni les réponses réelles
du service. Une connexion jamais essayée en vrai peut fermer l'appli à son premier usage (Aria Vault 0.9.0, demande
de certificat).

- [ ] Chaque connexion sortante de la fiche projet est essayée en vrai, depuis l'exe de la prerelease, sur le service
  réel ou son environnement de test : une requête qui aboutit.
- [ ] Pour chacune, une erreur provoquée (jeton faux, réseau coupé) se dit dans la ligne d'état et au journal, sans
  fermer l'appli et sans afficher de secret. La recherche automatique d'une mise à jour ne se dit qu'au journal.
- [ ] À la fin de la recette, le Journal n'a aucune ligne « plantage ».

## Budget

Les valeurs de la ligne « Budget » de la fiche projet, relevées sur la prerelease. La taille de l'exe vient déjà de
`BUILDINFO.txt`.

- [ ] Mémoire au repos : l'appli lancée, sur sa première page, sans tâche en cours et sans y toucher pendant deux
  minutes ; la mémoire de l'appli, processus WebView2 compris, relevée dans le Gestionnaire des tâches, est sous le budget
  de la fiche.
- [ ] Délai d'ouverture : du double clic sur l'exe à la fenêtre utilisable (sa première page affichée, un clic qui
  répond), sur trois lancements ; le plus lent est sous le budget de la fiche.
- [ ] Fenêtre cachée : fond animé actif, la fenêtre réduite puis, pour une appli en arrière-plan, fermée vers la zone
  de notification ; sans tâche en cours, le processeur utilisé par l'appli, processus WebView2 compris, retombe près de
  zéro dans le Gestionnaire des tâches, sauf métier d'arrière-plan annoncé par la fiche.

## Mise à jour

La mise à jour depuis la version précédente ne s'essaie pas sur une prerelease : voir la dernière section.

- [ ] Pour la première version sur le socle : les données de l'ancienne version sont reprises, l'ancien dossier
  n'a pas changé, et ce qui n'a pas pu être repris est dit.
- [ ] Pour la première version sur le socle, après son premier lancement installé : aucune entrée de `Run` ne lance
  encore l'ancien exe (son nom peut différer de celui de l'appli), et aucun processus de l'ancienne version ne tourne
  après une ouverture de session.
- [ ] Pour la première version sur le socle : l'appli déclare `Appli::ancienne_version` avec tout ce que l'ancienne
  version a laissé sur un poste où elle a tourné (son exe, son entrée de démarrage sous un autre nom, ses dossiers
  dans `AppData`, son journal) ; la liste est relevée sur ce poste, pas supposée.
- [ ] Pour la première version sur le socle : à la première ouverture après la reprise (ou à la suivante, si
  l'assistant s'ouvrait), la fenêtre propose d'elle-même de ranger l'ancienne version, une seule fois ; les Paramètres
  montrent ensuite ce qui reste ; « Ranger l'ancienne version » le déplace dans `sauvegardes\ancienne-version-<date>\`,
  l'appli et ses données marchent toujours après, et il ne reste au panneau que « Effacer l'ancienne version ».
- [ ] Pour la première version sur le socle : « Effacer l'ancienne version » dit ce qui part, la place et que c'est
  définitif ; « Annuler » n'efface rien ; après l'accord, le dossier n'est plus dans `sauvegardes\`, les autres
  sauvegardes y sont toujours, l'appli et ses données marchent, et le panneau disparaît.

## Journal, restauration et désinstallation

- [ ] Un réglage changé laisse au journal une ligne qui dit quel champ a changé, et de quoi à quoi.
- [ ] « Exporter le diagnostic » (page Journal), collé dans un éditeur : ni secret, ni nom d'un document que l'appli
  vient de réécrire ou de restaurer, ni chemin de ton profil, qui y devient `%USERPROFILE%`.
- [ ] Une sauvegarde se restaure depuis l'interface, après une sauvegarde de l'état actuel ; avant de restaurer, le
  dialogue montre les réglages qui changeraient.
- [ ] « Désinstaller » retire le démarrage avec Windows, le raccourci et `programme\` (pour une appli élevée en
  permanence, son dossier de `Program Files`, avec l'accord de Windows) ; les données restent, et l'appli dit où elles
  sont. Quelques secondes après la fermeture, `cache\desinstallation` a disparu aussi.
- [ ] « Désinstaller » avec « Supprimer aussi mes données » cochée : une fois l'appli fermée,
  `%USERPROFILE%\.Aria-<Nom>` a disparu, et `%USERPROFILE%\.Aria` est intact. Le dialogue a nommé tout ce qui part, ce que
  l'appli range à elle compris (`Appli::contenu_des_donnees`).
- [ ] Appli qui garde des dossiers (`Appli::garder_a_l_effacement`, `Appli::garder_selon`) : case cochée ou non, le bilan
  les nomme avec ce qu'ils contiennent et ne conseille pas de supprimer le dossier entier ; case cochée, ils sont
  toujours là une fois l'appli fermée.
- [ ] Appli qui déclare des retraits (`Appli::a_la_desinstallation`) : le dialogue les annonce, chacun donne sa ligne
  au bilan et au journal, ce qu'elle avait posé a disparu, et un accord de Windows refusé n'arrête pas les autres.

## Modules en option

Seulement ceux que l'appli active (fiche projet, « Modules en option »).

- [ ] **Démarrage avec Windows** : la case suit l'état réel ; `--silencieux` démarre l'appli dans l'icône de
  notification.
- [ ] **Icône de notification** : elle passe pleine, avec une ligne dans le bloc « État » de son menu, quand le métier
  de l'appli tourne, et redevient délavée quand il s'arrête ; chaque ligne propre à l'appli dans son menu fait ce
  qu'elle dit, et une ligne pas encore possible est grisée. Une alerte que l'appli retire à l'ouverture
  (`sur_ouverture`) quitte l'icône dès que la fenêtre revient. Le menu se parcourt au clavier (flèches, Début, Fin,
  Entrée), et le clic droit l'ouvre encore après Échap et après Alt+F4.
- [ ] **Fichiers** : les fenêtres « Ouvrir », « Enregistrer » et « Choisir un dossier » de Windows s'ouvrent devant
  l'appli ; un fichier déposé sur la fenêtre arrive ; un fichier réécrit a sa copie dans le Journal ; une case de
  « Fichiers associés » ajoute l'appli à « Ouvrir avec », un double-clic sur un fichier l'ouvre, la désinstallation
  retire l'association.
- [ ] **Notifications** : montrée fenêtre réduite, jamais fenêtre devant ; un clic ramène la fenêtre ; la case des
  Paramètres les coupe ; la désinstallation retire l'inscription.
- [ ] **Raccourcis** : un raccourci marche fenêtre cachée ; « Changer » prend une nouvelle combinaison, « Couper » le
  désactive ; une combinaison déjà prise par un autre programme est signalée, jamais forcée.
- [ ] **Téléchargement vérifié** : un gros fichier coupé en route (réseau coupé, appli fermée) se dit ; relancé, il
  reprend là où il en était.
- [ ] **Moteur local** : le moteur démarre, répond, et une mise à jour hors de la plage acceptée n'est pas proposée.
  L'appli fermée pendant qu'il tourne, puis arrêtée par le Gestionnaire des tâches, ne laisse aucun processus derrière
  elle.
- [ ] **Droits administrateur** : chaque opération déclarée demande l'accord de Windows ; refuser ne casse rien ; le
  Journal note chaque essai.
- [ ] **Bibliothèques livrées** (`Appli::dll_livrees`), sur un compte dont l'interface n'a pas les droits :
  l'installation depuis le zip, l'opération qui charge la bibliothèque et la désinstallation passent ; un autre `.dll`
  posé à côté de l'exe du zip fait refuser l'installation.
- [ ] **Corbeille** : un fichier et un dossier envoyés se retrouvent dans la corbeille de Windows, et « Restaurer » les
  remet en place ; un fichier d'une clé USB, un fichier plus gros que la corbeille et un fichier ouvert ailleurs restent
  à leur place, avec la raison.
- [ ] **Réglages de Windows à rendre** : chacun reprend sa valeur d'avant quand l'appli n'en a plus besoin, à la
  désinstallation, et au lancement qui suit un arrêt par le Gestionnaire des tâches ; changé à la main entre-temps, il
  garde la valeur choisie.
- [ ] **Échanges** : une lecture répond sans accord ; une action ouvre le dialogue, « Refuser » et une minute sans
  réponse refusent ; le port pris au lancement donne un port libre annoncé ; l'annonce disparaît à la fermeture.

## Fenêtre

- [ ] La fenêtre principale s'affiche avec son contenu, jamais vide, et le journal note « interface montée ». Après
  l'ajout ou la montée d'une bibliothèque de l'interface, c'est l'exe qui le vérifie, pas les tests : avec
  `freezePrototype` (`tauri.conf.json`), une bibliothèque qui écrit sur un prototype (`o.toString = …`) échoue au
  chargement et laisse la fenêtre vide, tests et CI verts.
- [ ] Relancer l'exe ramène la fenêtre déjà ouverte, même rangée dans l'icône de notification, sans en ouvrir une
  seconde ; `Aria-<Nom>.exe --quitter` la ferme comme « Quitter ».
- [ ] Appli qui remet des choses en place avant de quitter (`Appli::avant_de_quitter`) : « Quitter », `--quitter` et la
  fermeture de la session les remettent, et le journal ne dit pas « arrêt quand même ». Après un arrêt forcé
  (Gestionnaire des tâches), le lancement suivant les remet.
- [ ] La fenêtre se déplace en l'attrapant n'importe où dans la bande du haut, chemin, pastilles et logo du menu
  compris ; un double clic l'agrandit, un autre la rend à sa taille.
- [ ] Réduite au plus petit (900 × 600) puis en plein écran : rien ne déborde, aucune case n'est séparée de son texte,
  aucune rangée de boutons ne se casse, sur chaque page de l'appli, Journal et Paramètres compris.

## Accessibilité

- [ ] Le parcours principal se fait entièrement au clavier, et le focus se voit partout.
- [ ] Windows réglé sur « moins d'animations » : le fond animé devient une image fixe.
- [ ] Le fond animé est le motif de la fiche (ligne « Fond animé »), pas celui du socle ni l'exemple du squelette.

## Juste après l'avoir rendue courante

Une appli installée ne lit que la version courante et écarte les préversions : une mise à jour ne se propose qu'à partir
de là, à toi comme aux utilisateurs. Joue ces cases tout de suite. Si l'une ne se coche pas, publie une version
corrective `vX.Y.(Z+1)` : une version publiée ne change plus (`CONTRIBUTING.md`, « Retour arrière »).

- [ ] Depuis la version courante précédente, réellement installée : la mise à jour est proposée, s'installe et
  garde l'ancienne version dans `sauvegardes\versions\`. Avec des bibliothèques livrées (`Appli::dll_livrees`), elle
  passe aussi sur un compte dont l'interface n'a pas les droits.
- [ ] Réglages, journal et secrets sont retrouvés après la mise à jour.
- [ ] Une version d'essai (`X.Y.Z-essai.N`) se voit proposer la version publiée `X.Y.Z`, et aucune version publiée ne
  se voit proposer une version d'essai.
- [ ] Pour une appli qui refuse la mise à jour quand elle est occupée (`Appli::empecher_mise_a_jour`) : pendant ce qui
  l'occupe, « Installer la mise à jour » montre sa raison et rien ne change ; une fois fini, la mise à jour s'installe.
  Si elle ferme sa file pendant ce temps (`Appli::pendant_mise_a_jour`), un travail demandé entre la fin du
  téléchargement et la relance est refusé ou attend, jamais perdu.
