# 0021 : les fichiers du socle commun arrivent par la PR de montée

Date : 2026-12-21. Précise [0007](0007-socle-partage.md).

## Contexte

La PR « Monter le socle » monte la crate `aria-coeur` et le paquet `aria-interface` (décision 0007). Les fichiers du
socle commun, ceux de `tools/socle.txt` (contrat, décisions, outils du dépôt), restent à reprendre à la main à chaque
version, d'après `docs/MODELE-JOURNAL.md` et ce que signale `tools/verifier-socle.ps1`.

Cette reprise à la main ne se fait pas. Au relevé de `tools/etat-flotte.ps1` du 20 décembre, Aria-MD, Aria-Portail et
Aria-Vault avaient de 17 à 21 fichiers du socle commun en retard, alors que leur PR de montée à la v2.17.0 venait
d'être fusionnée. Il leur manquait par exemple les décisions 0018 à 0020 et `tools/monter-socle.ps1`, dont leur propre
workflow de montée a besoin dans sa dernière version. Le contrat d'une appli peut ainsi dire autre chose que celui du
modèle, alors qu'il « fait foi ».

## Décision

- La PR « Monter le socle » reprend aussi les fichiers du socle commun, tels qu'ils sont au tag de la version montée :
  la liste `tools/socle.txt` de ce tag, elle comprise, et chaque fichier qu'elle nomme. Ils partent dans le même
  commit que la crate et le paquet, et la CI de l'appli les teste ensemble.
- `tools/monter-socle.ps1 -Action Fichiers` fait la reprise : il lit le tag du dépôt modèle public par git et pose les
  fichiers par git, octet pour octet. `-Montrer` dit ce qui changerait sans rien poser.
- Un fichier que la nouvelle liste ne nomme plus reste dans l'appli : le retirer est un geste à la main.
- La liste vient d'un autre dépôt : un chemin qui sortirait du dépôt, viserait `.git` ou un workflow est refusé, et la
  montée s'arrête.
- Les workflows ne font jamais partie du socle commun : ils ont des marqueurs propres à chaque appli, et le jeton
  d'Actions ne peut pas les pousser. Ils restent à reporter à la main, comme le dit le journal du modèle.

### Ce qui n'est pas retenu

- **Lire chaque fichier par l'API de GitHub** : le contenu passerait par la console de PowerShell, qui change
  l'encodage selon la version ; git écrit les octets tels quels, sous PowerShell 7 comme sous Windows PowerShell 5.1.
- **Une PR à part pour les fichiers** : deux PR par version, à relire et fusionner ensemble, pour un même tag.

## Conséquences

- Une appli qui fusionne sa PR de montée a le socle commun de la version montée, sans reprise à la main.
- La PR de montée grossit : le diff montre les fichiers repris, que tu relis comme le reste.
- Une appli dont le workflow de montée est antérieur à cette décision ne reprend rien d'elle-même : elle reprend une
  dernière fois à la main `tools/socle.txt`, les fichiers qu'il nomme et `.github/workflows/monter-socle.yml`.
- Une appli dont la crate est déjà à la dernière version ne reçoit pas de PR de montée, donc aucune reprise :
  `tools/verifier-socle.ps1` reste le contrôle.
- La montée lit le dépôt modèle par le réseau, comme elle le faisait déjà pour sa dernière release.

## À revoir si

- une appli a besoin de garder un fichier du socle commun différent du modèle ;
- le dépôt modèle devient privé : la lecture du tag demanderait alors un jeton ;
- les workflows deviennent des workflows réutilisables, sans marqueurs : ils pourraient alors arriver par la même PR.
