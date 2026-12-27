# 0025 : une appli qui reste en fond cherche une mise à jour une fois par jour

Date : 2026-12-25.

## Contexte

L'appli cherchait une nouvelle version à son lancement, ou au clic sur « Vérifier maintenant ». Une appli qui sert en
arrière-plan démarre avec Windows et reste dans son icône : elle peut tourner des jours sans se relancer. Une Aria-Vault
ouverte la veille d'une version corrective ne l'a jamais proposée (issue #540). L'essai du lancement était aussi le
seul : si le réseau manquait à l'ouverture de session, rien ne se refaisait.

## Décision

- Une appli en fond (`en_fond` dans son identité) cherche au lancement, puis une fois par jour. Les autres ne cherchent
  qu'au lancement, comme avant.
- Une recherche qui échoue se refait l'heure suivante, jusqu'à ce qu'elle aboutisse. Le journal ne garde qu'une ligne
  par série d'échecs.
- L'heure est celle de Windows : un PC qui sort de veille n'attend pas un jour de plus.
- La même case des Paramètres coupe tout, sans relancer l'appli, et son texte dit le rythme.
- L'annonce ne change pas : l'icône et le bandeau. Une version déjà annoncée ne se redit pas, et rien ne se télécharge ni
  ne s'installe sans accord.

## Conséquences

- Une appli en fond envoie une requête par jour à `api.github.com`, au lieu d'une par lancement. GitHub en accepte
  soixante par heure et par adresse, bien plus que toute la famille réunie.
- Un tour par heure, sans rien lire ni demander tant que le jour n'est pas passé : la sobriété (décision 0015) tient.
- Une fenêtre fermée dans l'icône ne montre pas le bandeau : seul le texte de l'icône change, jusqu'à la prochaine
  ouverture.
- Une version publiée peut attendre un jour avant d'être proposée.

## À revoir si

- une version corrige une faille grave : un jour d'attente et une icône discrète ne suffiraient pas (issue #265) ;
- GitHub abaisse la limite des requêtes sans compte ;
- une appli qui n'est pas en fond reste ouverte des jours, elle aussi.
