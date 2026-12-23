# 0018 : dans une appli élevée en permanence, l'interface tourne sans droits et un processus élevé à part agit

Date : 2026-12-13. Acceptée. Revoit la partie « toute l'appli tourne élevée » de
[0017](0017-appli-elevee-dossier-reserve.md) ; le reste de 0017 (installation dans `%ProgramFiles%`, tâche de
démarrage, contrôle des droits du dossier) tient. [0019](0019-lectures-hors-du-journal.md) précise ce qui va au
journal.

## Contexte

La décision 0017 supposait que toute l'appli, interface comprise, tourne élevée, et notait que la fenêtre de Tauri
(WebView2) devait encore le prouver. Elle ne le fait pas : une appli élevée ne s'ouvre pas (issue #252).

**Mesuré le 2026-12-13** (Windows 11 26300, contrôle de compte classique, WebView2 158.0.4370.61) : l'appli tourne avec
les droits administrateur, mais le navigateur de WebView2 qu'elle lance tourne sans eux, **même quand il reçoit
`--do-not-de-elevate`**. Il ne peut pas écrire son dossier de données, placé sous `%ProgramFiles%`, et la fenêtre n'est
pas créée. Aria Cockpit avait mesuré la même chose sans l'argument.

La question : où mettre la frontière entre ce qui affiche et ce qui a les droits.

## Décision

- **L'interface tourne sans droits**, comme dans toute appli Aria. Son dossier WebView2 retourne dans
  `%USERPROFILE%\.Aria-<Nom>\cache\webview`.
- **Un processus élevé à part**, le même exe installé dans `%ProgramFiles%` lancé avec un argument, fait seul ce qui
  exige les droits, y compris les boucles qui durent (courbe de ventilateur, assistant de réglage). Ce n'est pas un
  service de Windows : il vit et meurt avec l'appli.
- Il démarre avec l'accord de Windows à chaque lancement à la main, et par la tâche planifiée de 0017 à l'ouverture de
  session. L'interface est lancée sans droits dans les deux cas.
- **Il n'accepte qu'une liste fermée d'opérations**, déclarées dans le code de l'appli et nommées dans sa fiche, aux
  valeurs bornées. Il ne reçoit jamais un chemin, une commande, une clé de registre ou un nom de tâche libres. Chaque
  demande est traitée comme une entrée non fiable et notée au journal.
- **Le canal** est un tube nommé réservé au compte de l'utilisateur et au système ; le processus élevé vérifie que le
  client est l'exe installé.
- **L'installation, la mise à jour et la désinstallation** ne passent pas par ce canal : elles gardent l'élévation par
  opération de [0011](0011-modules-par-windows.md), avec l'accord de Windows.

### Ce qui n'est pas retenu

- **Garder l'hôte élevé et déplacer seulement le dossier de WebView2 dans le profil.** C'est le plus petit changement,
  et l'appli s'ouvrirait probablement (pas essayé). Mais tout le programme élevé resterait piloté par un navigateur
  sans droits, que les autres programmes du même compte peuvent atteindre : toutes ses commandes deviendraient un
  chemin possible vers les droits administrateur.
- **Un dossier ouvert en écriture sous `%ProgramFiles%`** : le même défaut, et la règle du dossier réservé est perdue.
- **Une stratégie machine ou un WebView2 figé livré avec l'appli** : la première change un réglage de tout le poste, le
  second laisse un navigateur sans correctifs de sécurité.

## Conséquences

- L'appli s'ouvre sans dépendre du choix de WebView2 sur les droits.
- Ce qui peut être demandé avec les droits se limite à une liste courte et relisible.
- **Ce n'est pas une barrière complète** : pendant que l'appli tourne, un programme du même compte qui prend la place
  de l'interface peut demander les opérations de la liste. La vérification du client le gêne sans l'empêcher. Chaque
  opération se conçoit donc pour rester sans danger quel que soit le demandeur (une courbe de ventilateur a un
  plancher que la demande ne peut pas abaisser), et le README de l'appli le dit dans « Limites à connaître ».
- L'interface écrit de nouveau dans `%USERPROFILE%\.Aria-<Nom>`, qui ne peut plus être réservé aux administrateurs. Le
  processus élevé n'y charge aucun code et valide ce qu'il y lit, comme le demandait déjà 0017.
- Chantier dans le socle : le canal, le processus élevé, le manifeste, la tâche, le contrat et la fiche. Cockpit doit
  y déplacer son code qui exige les droits.
- L'essai `tools/essais/elevee.ps1` n'a pas vu le défaut : un essai avec un compte à jeton filtré, sur l'exe et avec la
  fenêtre ouverte, fait partie de la recette tant que la CI ne sait pas le jouer.

## À revoir si

- WebView2 permet, de façon documentée, de garder un navigateur élevé avec un hôte élevé ;
- la liste des opérations d'une appli s'allonge au point de revenir à « tout faire avec les droits » ;
- une appli ne peut pas exprimer un besoin en opérations bornées ;
- Windows propose un canal qui authentifie vraiment l'appli cliente.
