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

## Mise à jour

- [ ] Depuis la version courante précédente, réellement installée : la mise à jour est proposée, s'installe et
  garde l'ancienne version dans `sauvegardes\versions\`.
- [ ] Réglages, journal et secrets sont retrouvés après la mise à jour.
- [ ] Pour la première version sur le socle : les données de l'ancienne version sont reprises, l'ancien dossier
  n'a pas changé, et ce qui n'a pas pu être repris est dit.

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

## Accessibilité

- [ ] Le parcours principal se fait entièrement au clavier, et le focus se voit partout.
- [ ] Windows réglé sur « moins d'animations » : le fond animé devient une image fixe.

## Modules activés

Seulement ceux que la fiche déclare.

- [ ] Démarrage avec Windows : la case suit l'état réel ; `--silencieux` démarre l'appli dans l'icône de notification.
- [ ] Moteur local : le moteur démarre, répond, et une mise à jour hors de la plage acceptée n'est pas proposée.
- [ ] Notifications : elles se coupent dans les réglages.
- [ ] Raccourcis globaux : un conflit avec un autre programme est signalé.
- [ ] Fichiers : un fichier réécrit a sa copie dans `sauvegardes\` ; une association n'est posée qu'avec accord et
  part à la désinstallation.
