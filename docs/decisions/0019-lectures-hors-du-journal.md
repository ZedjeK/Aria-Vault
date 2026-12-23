# 0019 : les lectures du processus élevé ne vont pas au journal

Date : 2026-12-14. Précise [0018](0018-interface-sans-droits.md), qui disait « chaque demande est notée au journal ».

## Contexte

Une page qui suit une opération longue (un assistant de réglage, une courbe de ventilateur) relit l'état du processus
élevé environ une fois par seconde. Le journal garde un nombre borné d'opérations : en quelques minutes, ces lectures
en chassaient tout le reste (signalé par Aria Cockpit, issue #273).

## Décision

- Une **demande** (`demander_eleve`) est toujours notée, comme avant.
- Une **lecture** (`interroger_eleve`) n'est pas notée quand elle réussit. Un échec l'est, une seule fois tant qu'il
  se répète à l'identique.
- Une lecture **ne lance jamais** le processus élevé : aucune demande de Windows ne part d'une page qui se rafraîchit.
- Une lecture ne sert qu'à lire. Ce qui change quelque chose passe par une demande.

## Conséquences

- Le journal reste lisible pendant qu'une opération longue tourne.
- Le socle ne peut pas vérifier qu'une lecture ne change rien : c'est à la relecture du code de l'appli de le tenir.
- Le processus élevé répond à la même liste d'opérations dans les deux cas : la différence est ce que note
  l'interface, qui n'est de toute façon pas de confiance.

## À revoir si

- une appli change quelque chose par une lecture ;
- le journal doit pouvoir prouver ce qui a été demandé avec les droits : il faudrait alors qu'il soit écrit par le
  processus élevé, hors du profil.
