# 0020 : une appli élevée en permanence peut livrer des bibliothèques déclarées

Date : 2026-12-17. Acceptée. Précise [0011](0011-modules-par-windows.md) et
[0017](0017-appli-elevee-dossier-reserve.md).

## Contexte

Le socle refuse toute élévation si un `.dll` est posé à côté de l'exe : Windows pourrait le charger dans la copie
élevée (0011). Une appli peut pourtant avoir besoin d'en livrer un, comme la bibliothèque d'un pilote réseau, que son
éditeur demande d'installer à côté de l'application. L'installation par l'exe ne copie que des fichiers à la racine, et
la désinstallation ne retire que ce que `fichiers.txt` nomme (issue #333).

Une appli élevée en permanence est protégée autrement : son programme est dans `Program Files`, que seuls les
administrateurs modifient (0017), et les bibliothèques importées ou chargées par leur nom viennent de System32
(`/DEPENDENTLOADFLAG`, `SetDefaultDllDirectories`). Une bibliothèque posée là n'est chargée que si le code la désigne.

## Décision

- Une appli **élevée en permanence** déclare les bibliothèques qu'elle livre, chacune par son nom et son SHA-256,
  compilés dans l'exe : `Appli::dll_livrees`. Une autre appli qui en déclare ne se lance pas : dans un dossier du profil,
  le fichier se remplacerait entre son contrôle et son chargement.
- La garde d'élévation accepte un `.dll` voisin **déclaré et à la bonne empreinte**, et lui seul. Tout autre reste
  refusé.
- Le socle charge la bibliothèque (`droits::charger_dll_livree`) : depuis le programme installé, dont il vérifie les
  droits, après avoir revérifié l'empreinte sur un fichier tenu ouvert en lecture seule, par son chemin complet, avec ses
  dépendances prises dans System32. L'appli ne la charge pas autrement.
- La bibliothèque est à plat à côté de l'exe et dans `fichiers.txt` : installation, paquet et désinstallation ne
  changent pas. La mise à jour retire celle que la nouvelle version ne livre plus.

### Ce qui n'est pas retenu

- **Un sous-dossier livré** : il ouvre les chemins relatifs dans `fichiers.txt`, que le socle refuse exprès, pour le
  même résultat.
- **La bibliothèque embarquée dans l'exe et écrite au lancement** : aucune protection ne change, mais un fichier reste
  après la désinstallation, et l'éditeur du pilote demande de livrer la bibliothèque à côté de l'application.

## Conséquences

- La protection commune gagne une exception, bornée à un nom et une empreinte que seul un nouvel exe peut changer.
- Une version dont la bibliothèque ne correspond pas à sa déclaration ne peut plus s'élever, ni pour se mettre à jour
  ni pour se désinstaller : on la réinstalle depuis le zip d'une version saine. L'appli le vérifie dans sa compilation.
- Au premier lancement, le zip décompressé est dans un dossier que le profil peut modifier (0017). Une bibliothèque
  remplacée là après le contrôle ne se charge pas : son empreinte diffère.
- Ce qu'un pilote pose dans Windows (une carte réseau, un service) reste à l'appli : la fiche le dit, et la
  désinstallation de l'appli ne le retire pas d'elle-même.

## À revoir si

- une appli qui s'élève par opération a besoin d'une bibliothèque ;
- une bibliothèque en exige d'autres qui ne sont pas dans System32 ;
- Windows propose de limiter le chargement d'un processus à des fichiers signés par un éditeur donné, sans service.
