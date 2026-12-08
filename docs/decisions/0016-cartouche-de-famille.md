# 0016 : la cartouche de famille autour du A, le même pour toutes les applis

Date : 2026-12-07.

## Contexte

Jusqu'ici, chaque appli se distinguait par un élément orange dessiné dans le A néon de la famille (`docs/logo.svg`).
La refonte d'Aria Vault a montré les limites de cette règle :

- l'élément, dessiné dans le A, restait petit et technique, et se lisait mal sur une icône ;
- chaque appli touchait au A : la famille n'avait plus de logo commun, et rien ne vérifiait qu'il restait le même ;
- l'auteur voulait que le logo de base ne soit plus modifié, et qu'un même habillage serve à toutes ses applis.

Dix écrins ont été dessinés autour du A (écu, médaille, sceau, armoiries, hexagone, affiche, cartouche, ailes,
écusson, fanion). L'auteur a choisi la **cartouche**, et pour les petites tailles une **mini-cartouche à bande
pleine** (maquettes de la refonte d'Aria Vault, 2026-12-07).

## Décision

- Le **A de la famille** (`docs/logo.svg`) est le même dans toutes les applis et ne se modifie pas. Il fait partie du
  socle commun (`tools/socle.txt`).
- Le **symbole** de l'appli (`docs/symbole.svg`) est le seul dessin qui lui est propre : des traits sans couleur,
  centrés dans un carré de -12 à 12, lisibles à 16 px. La cartouche lui donne sa couleur et son épaisseur.
- La **cartouche** (`docs/cartouche.svg`) : un cadre biseauté au liseré cyan, un en-tête « ARIA » avec trois carrés
  orange, une vitrine qui montre le A, un pied orange avec le symbole et le nom de l'appli en capitales.
- La **mini-cartouche** (`docs/icone.svg`) : le A en haut, puis le symbole en sombre sur une bande orange pleine. Elle
  est l'icône Windows (exe, barre des tâches, raccourci, icône de notification) et le logo du menu latéral : la
  grande cartouche n'est pas lisible en 44 px.
- L'**aperçu GitHub** (`docs/apercu-github.png`, 1280 x 640) : la cartouche, le nom et la promesse. Aucune API ne le
  dépose : il se met à la main dans les réglages du dépôt (Social preview).
- `tools\icone.ps1` assemble les trois SVG à partir du A, du symbole, du nom (`productName`) et de la promesse (fiche),
  puis en tire l'icône et les PNG. Les SVG assemblés ne se modifient pas à la main.
- `init.ps1` demande le symbole (`-Symbole`) à la place de l'élément orange ; `-ElementOrange` reste accepté.

## Conséquences

- Une appli créée avant cette décision dessine son symbole dans `docs/symbole.svg`, reprend le A commun dans
  `docs/logo.svg` (vérifié par `tools\verifier-socle.ps1`), prend le nouveau `tools\icone.ps1` de sa stack et le
  lance. Son ancien élément orange peut servir de point de départ au symbole.
- L'icône de notification reste délavée quand rien n'est actif : la pastille et le délavé s'appliquent à la
  mini-cartouche entière.
- Un symbole vide laisse le pied de la cartouche et la bande orange sans dessin : l'oubli se voit, comme avant.

## À revoir si

- un symbole ne se lit pas à 16 px malgré la bande pleine : la mini-cartouche se redessine pour toute la famille ;
- GitHub ouvre une API pour l'aperçu du dépôt : `tools\proteger-depot.ps1` pourra le poser.
