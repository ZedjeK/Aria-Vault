# 0015 : la sobriété, rien pour l'affichage fenêtre cachée

Date : 2026-12-05.

## Contexte

Le contrat fixe un budget (taille de l'exe, mémoire au repos, délai d'ouverture) et met le fond animé en pause quand la
fenêtre est cachée. Il ne dit rien du reste : relectures périodiques, rendu, écritures répétées, réglages « pour aller
plus vite ». Plusieurs applis de la famille restent ouvertes en arrière-plan : ce qui y tourne sans être vu coûte du
processeur et de la batterie pour rien.

## Décision

- Fenêtre cachée, tout ce qui ne sert qu'à l'affichage s'arrête, dans l'interface comme dans le cœur. Les tâches de
  l'utilisateur et le métier d'arrière-plan continuent.
- L'appli s'abonne aux événements plutôt que de relire sa source à intervalle fixe.
- Les données qui changent sans cesse s'écrivent par paquets.
- Un réglage de performance ne se livre qu'avec une mesure avant et après.
- La recette vérifie sur l'exe que le processeur retombe fenêtre cachée.

Les règles sont dans le contrat, section « Sobriété ».

## Conséquences

- Une appli qui relit une source en boucle pour son affichage doit s'abonner à un événement, ou arrêter la boucle
  fenêtre cachée.
- La recette compte une case de plus.
- Cette décision ne fixe aucun chiffre : les budgets restent dans la fiche de chaque appli.

## À revoir si

- la mesure montre que WebView2 continue de travailler pour une fenêtre cachée : le socle devra alors mettre
  l'affichage en pause lui-même, sur un événement envoyé par le cœur ;
- une appli a besoin d'un affichage à jour sans fenêtre visible.
