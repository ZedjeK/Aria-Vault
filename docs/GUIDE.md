# Guide des applis Aria

Ce qui est pareil dans toutes les applis Aria : les installer, les mettre à jour, retrouver ses données, revenir en
arrière, les désinstaller. Ce qui est propre à une appli est dans son README.

Dans ce guide, `<Nom>` est le nom de l'appli : `Aria-Atlas` pour Aria Atlas, par exemple.

## Installer

1. Télécharge le zip de la version depuis la page des versions du dépôt de l'appli.
2. Décompresse-le en entier : clic droit, « Extraire tout ». Lancé depuis l'aperçu du zip dans l'Explorateur, l'exe
   ne s'installe pas : il te demande de décompresser d'abord.
3. Lance l'exe du dossier obtenu et choisis « Installer ». L'appli se range dans `%USERPROFILE%\.Aria-<Nom>\programme`
   et se relance de là. « Annuler » la ferme sans rien installer.
4. Au premier lancement, un assistant présente l'appli et règle l'essentiel. Il se rouvre depuis les Paramètres.

Si Windows affiche « Windows a protégé votre ordinateur », l'exe n'est pas encore signé : « Informations
complémentaires », puis « Exécuter quand même ». L'empreinte du zip (`Get-FileHash`) doit être celle du fichier
`.sha256` publié avec la version.

## La fenêtre

Pour la déplacer, attrape-la n'importe où en haut : la barre du titre, ses pastilles ou le logo en haut du menu ; un
double clic l'agrandit ou la rend à sa taille. Elle se réduit jusqu'à 900 × 600 et reste lisible jusqu'au plein
écran ; en fenêtre étroite, le détail des pastilles s'affiche en passant la souris dessus.

## Mettre à jour

Au lancement, l'appli regarde s'il existe une nouvelle version, si la case des Paramètres le permet. Une appli qui reste
dans son icône près de l'horloge regarde ensuite une fois par jour. Un bandeau le dit, et le texte de l'icône aussi ;
rien ne s'installe sans ton clic. La version remplacée est gardée dans `sauvegardes\versions\`. Une version d'essai
(son numéro finit par `-essai.N`) ne te propose que la version publiée qui la remplace. Si l'appli est occupée (une
partie, un calcul en cours), elle refuse de s'installer et te dit pourquoi : réessaie une fois qu'elle a fini.

## Où sont tes données

Tout ce qu'une appli garde est dans `%USERPROFILE%\.Aria-<Nom>` :

| Dossier ou fichier | Contenu |
| --- | --- |
| `reglages.json` | tes réglages |
| `journal.json` | les 500 dernières opérations |
| `sauvegardes\` | une copie datée avant chaque modification, et les versions précédentes de l'appli |
| `secrets\` | ce que l'appli garde de secret, chiffré pour ton compte Windows |
| `cache\` | ce que l'appli recrée au besoin |
| `programme\` | l'appli installée |

Les applis qui utilisent des modèles ou des moteurs locaux (IA, génération d'images) les partagent dans
`%USERPROFILE%\.Aria` : un modèle n'est téléchargé et gardé qu'une fois pour toute la famille. Ce dossier ne contient
ni réglage, ni secret, ni donnée personnelle. Une appli qui le propose peut le placer sur un autre disque, une seule
fois pour toutes les applis : l'ancien contenu reste en place, à supprimer toi-même une fois le déplacement vérifié.
Un modèle ou un moteur ne s'efface que sur ta demande, après que l'appli t'a dit quelles autres applis s'en servent.

## Revenir en arrière

- **Un fichier** : page « Journal », panneau « Sauvegardes », « Restaurer ». L'état actuel est d'abord sauvegardé :
  rien n'est perdu.
- **L'appli** : quitte-la, puis copie les fichiers de `sauvegardes\versions\<version>\` à la place de ceux de
  `programme\`.

## Signaler un problème

Page « Journal », « Exporter le diagnostic » : le texte copié (version, Windows, réglages, dernières lignes du
journal) ne contient aucun secret, et le chemin de ton profil y devient `%USERPROFILE%`. Relis-le, puis colle-le dans
le formulaire de bug du dépôt de l'appli. Aucune appli Aria n'envoie rien d'elle-même.

## Fichiers

Une appli qui travaille sur tes fichiers ne touche que ceux que tu lui désignes : par la fenêtre « Ouvrir » ou
« Enregistrer » de Windows, en les déposant sur sa fenêtre, ou en les ouvrant depuis l'Explorateur. Avant de réécrire
un fichier, elle en garde une copie dans ses sauvegardes : le Journal permet de la restaurer.

Si l'appli sait ouvrir des types de fichiers, les Paramètres les montrent dans « Fichiers associés ». Une case cochée
ajoute l'appli à « Ouvrir avec » pour ce type ; elle ne prend le double-clic que si aucune autre appli ne l'a déjà, et
Windows te laisse changer ce choix (clic droit, « Ouvrir avec », « Choisir une autre application »). La désinstallation
retire ces associations.

## Notifications

Une appli qui en a besoin peut te prévenir par une notification de Windows : une tâche longue finie, une erreur qui
t'attend. Elle ne le fait que si sa fenêtre n'est pas devant toi, sans son, et jamais pour te faire revenir. Un clic
sur la notification ramène la fenêtre ; la case « Notifications » des Paramètres les coupe toutes.

## Raccourcis clavier

Une appli peut proposer des raccourcis qui marchent partout dans Windows, même sa fenêtre cachée. Les Paramètres les
montrent dans « Raccourcis clavier » : « Changer » attend la nouvelle combinaison (avec Ctrl, Alt ou Win ; Échap
annule), « Couper » le désactive. Si un autre programme utilise déjà la combinaison, l'appli le dit et ne la prend
pas : choisis-en une autre.

## Droits administrateur

Une appli Aria tourne avec tes droits. Si une opération précise exige ceux d'administrateur (régler le pare-feu, par
exemple), Windows te demande ton accord dans sa propre fenêtre, pour cette seule opération ; refuser ne casse rien,
l'opération n'est simplement pas faite. Le Journal note chaque demande. Une appli qui en a besoin en permanence (sa
fiche le dit) demande ton accord à chaque lancement, et s'installe dans `Program Files` plutôt que dans ton dossier : un
programme sans droits ne peut pas y remplacer son exe.

## Échanges entre applis

Des applis Aria peuvent travailler ensemble sur ton PC, sans rien envoyer ailleurs : une appli en interroge une autre
sur la boucle locale (`127.0.0.1`), avec un jeton tiré à chaque lancement. Une simple lecture passe sans te déranger ;
une action qui modifie quelque chose ouvre un dialogue « Une autre appli demande une action » : rien n'est fait sans
« Accepter », et sans réponse en une minute, c'est refusé. Le Journal note chaque demande.

## Désinstaller

Paramètres, « Désinstaller » : l'appli retire le démarrage avec Windows (s'il existe), le raccourci du Bureau s'il
pointe vers elle, puis `programme\` une fois fermée. Tes données restent dans `%USERPROFILE%\.Aria-<Nom>`, sauf si tu
coches « Supprimer aussi mes données » : ce dossier est alors effacé une fois l'appli fermée (réglages, journal,
sauvegardes, secrets et tout ce que tu as créé dans l'appli compris, sans retour possible). Le dossier commun `%USERPROFILE%\.Aria`, partagé par les applis
Aria, reste dans tous les cas. Si le dossier de l'appli est encore là après la fermeture, supprime-le à la main, sauf
les dossiers que l'appli te dit garder (des modèles, par exemple).
