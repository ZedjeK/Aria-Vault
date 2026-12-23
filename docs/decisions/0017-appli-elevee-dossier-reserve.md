# 0017 : une appli qui tourne élevée s'installe dans un dossier réservé aux administrateurs

Date : 2026-12-09. Précise [0008](0008-installation-pour-toutes.md) et [0011](0011-modules-par-windows.md). La partie
« toute l'appli tourne élevée » est remplacée par [0018](0018-interface-sans-droits.md).

## Contexte

Le contrat prévoit les droits administrateur « pour la seule opération qui l'exige » : une copie élevée de l'exe la
lance, avec l'accord de Windows (UAC) à chaque fois (décision 0011). C'est le bon choix pour une appli qui a rarement
besoin de ces droits.

Certaines applis n'en sortent pas. Cockpit écrit sans arrêt dans des endroits réservés aux administrateurs : la courbe
de ventilateur (une écriture par seconde), l'assistant de réglage de la carte graphique (de nombreux changements de
fréquence pendant environ 45 minutes), les tâches planifiées du démarrage, les réglages de Windows et du pilote.
Demander l'accord de Windows à chaque geste est impossible. La décision 0009 compte aussi Shield parmi les applis
élevées.

La décision 0011 avait prévu ce cas : une telle appli « doit s'installer dans un dossier que seuls les administrateurs
modifient, ce qui sort de la décision 0008 ». La règle du contrat (« Droits du dossier ») demande que le dossier des
données et `programme\` ne soient modifiables que par le système et les administrateurs. Elle suppose qu'un dossier du
profil peut être verrouillé de cette façon.

**Essai du 2026-12-09** (Windows 11, session sans droits élevés). Un dossier du profil dont les droits n'accordent
l'écriture qu'au système et aux administrateurs refuse bien l'écriture. Mais un programme sans droits élevés, lancé
sous le même compte, peut le renommer depuis son dossier parent (le profil, qu'il contrôle), puis recréer le même
chemin avec son propre exe. Une tâche planifiée ou un lancement élevé qui vise ce chemin lance alors l'exe de ce
programme. Le contrôle de la règle ne le voit pas : il lit les droits du dossier au moment de la copie. Dans l'essai,
l'utilisateur était propriétaire du dossier ; le droit de renommer vient des droits sur le dossier parent, pas du
propriétaire, mais un essai du socle avec les administrateurs propriétaires le confirmera.

Un dossier du profil ne protège donc pas un exe élevé, même verrouillé. La version C# de Cockpit l'avait compris :
elle lance ses tâches élevées depuis une copie dans `Program Files`.

## Décision

- La ligne « Droits administrateur » de la fiche projet a trois valeurs : **non**, **par opération** (décision 0011,
  la règle par défaut) et **en permanence**.
- Une appli déclarée **en permanence** :
  - s'installe dans `%ProgramFiles%\Aria-<Nom>`, où Windows réserve l'écriture au système, aux administrateurs et à
    TrustedInstaller. Elle y garde aussi la version précédente (`versions\`) et ses moteurs éventuels. L'installation,
    la mise à jour et la désinstallation se font élevées ;
  - porte le manifeste `requireAdministrator` : Windows demande son accord à chaque lancement à la main, et jamais
    en cours d'usage ;
  - démarre avec Windows par une tâche planifiée aux privilèges les plus élevés, déclenchée à l'ouverture de session
    de l'utilisateur, qui lance l'exe de `%ProgramFiles%` avec `--silencieux` ; une entrée du registre ne peut pas
    élever sans demander l'accord. L'état de la tâche est relu du système, comme l'entrée de démarrage ;
  - vérifie, avant de copier et à son lancement, que son dossier d'installation n'est modifiable que par le système,
    les administrateurs et TrustedInstaller, propriétaire compris, et refuse de travailler élevée sinon ;
  - garde ses données dans `%USERPROFILE%\.Aria-<Nom>`, comme toute appli. Ce dossier est verrouillé de la même façon,
    mais c'est une défense en plus, pas la protection : l'appli le traite comme une entrée non fiable (elle n'y charge
    aucun code, n'y lance aucune commande, valide ce qu'elle y lit) et ne rétablit jamais une version du
    programme depuis `sauvegardes\`.
- Les applis sans droits, et celles qui n'en ont besoin que par opération, restent sous la décision 0008 :
  `%USERPROFILE%\.Aria-<Nom>\programme`.
- Le bouton « Désinstaller » d'une appli élevée en permanence retire `%ProgramFiles%\Aria-<Nom>`, la tâche planifiée
  et le raccourci, et garde les données.

## Conséquences

- Un programme sans droits élevés ne peut plus remplacer l'exe qu'une tâche ou un lancement élève.
- Toute l'appli tourne élevée, interface comprise. Elle n'affiche que du contenu local, sous la politique de sécurité
  du contrat ; que la fenêtre de Tauri (WebView2) fonctionne élevée reste à prouver par un essai avant la première
  appli concernée.
- Un accord de Windows à chaque lancement à la main ; un programme élevé fait ce qu'il veut de la machine : c'est la
  limite du modèle de droits de Windows, et le README de l'appli le dit dans « Limites à connaître ».
- Le premier lancement, depuis le zip décompressé, est élevé depuis un dossier que le profil peut modifier. L'accord de
  Windows reste le dernier garde-fou, comme avec la version C# de Cockpit.
- Un programme lancé sous le même compte peut toujours lire et modifier les données de l'appli.
- À faire dans le modèle, par des PR séparées de cette décision : la fiche, le guide et le contrat disent la valeur
  « en permanence » (dans cette PR) ; le socle apporte le manifeste, l'installation élevée, la tâche de démarrage et le
  contrôle des droits, avec un test qui rejoue l'essai du renommage ; une version du modèle sort ensuite.
- Une appli qui passe de « par opération » à « en permanence » change d'emplacement : sa migration le dit, et son
  ancien `programme\` est retiré avec accord.

## À revoir si

- un programme sans droits élevés ne peut plus renommer un dossier verrouillé du profil (changement de Windows, ou
  dossier parent lui-même protégé) ;
- la fenêtre de Tauri ne fonctionne pas élevée, ou Windows limite l'interface d'une appli élevée au point de gêner son
  usage ;
- une appli « en permanence » n'a en fait besoin des droits que pour peu d'opérations : elle repasse à « par
  opération » ;
- Windows propose une façon de lancer une opération élevée sans accord à chaque fois, depuis un exe du profil.
