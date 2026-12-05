// Le tutoriel « réserver l'adresse IP de ce PC sur la box » (un bail DHCP statique). Les textes sont ceux de la 0.8.x.
// Les libellés suivent les pages d'aide des opérateurs ; ils peuvent varier légèrement selon le modèle et la version du
// logiciel de la box.

export interface Box {
  id: string;
  nom: string;
  /** Où ouvrir l'interface de la box, quand elle a une adresse connue. */
  lien?: string;
  etapes: string[];
  astuce?: string;
}

export const BOXES: Box[] = [
  {
    id: 'freebox',
    nom: 'Freebox',
    lien: 'http://mafreebox.freebox.fr',
    etapes: [
      'Ouvre Freebox OS (mafreebox.freebox.fr) et connecte-toi avec ton mot de passe Freebox OS.',
      'Va dans « Paramètres de la Freebox », passe en « Mode avancé », puis ouvre « DHCP ».',
      'Onglet « Baux statiques » → « Ajouter un bail DHCP statique ».',
      'Saisis l’adresse MAC et l’adresse IP de ce PC (encadré « Ce PC »), puis enregistre.',
    ],
    astuce: 'Plus rapide : dans l’onglet « Baux actifs », fais un clic droit sur ce PC pour rendre son adresse permanente.',
  },
  {
    id: 'livebox',
    nom: 'Livebox',
    lien: 'http://192.168.1.1',
    etapes: [
      'Ouvre l’interface de la Livebox (192.168.1.1) et connecte-toi avec le mot de passe d’administration.',
      'Clique sur « Paramètres avancés », puis sur « Réseau ».',
      'Onglet « DHCP », rubrique « Baux DHCP statiques ».',
      'Choisis ce PC dans la liste des équipements, saisis son adresse IP (encadré « Ce PC »), puis clique sur « Ajouter ».',
    ],
    astuce: 'Le PC n’apparaît pas dans la liste ? Choisis « Équipement » en bas de la liste et saisis son adresse MAC à la main.',
  },
  {
    id: 'bbox',
    nom: 'Bbox',
    lien: 'https://mabbox.bytel.fr',
    etapes: [
      'Ouvre l’interface de la Bbox (mabbox.bytel.fr, ou 192.168.1.254) et identifie-toi.',
      'Rubrique « Services », puis « Configurer » sur la ligne « DHCP ».',
      'Ajoute une réservation d’adresse pour ce PC : son adresse MAC et l’adresse IP voulue (encadré « Ce PC »).',
      'Enregistre.',
    ],
    astuce: 'Si la Bbox refuse l’adresse, choisis-en une en dehors de la plage distribuée automatiquement, affichée sur la même page.',
  },
  {
    id: 'sfr',
    nom: 'Box SFR',
    lien: 'http://192.168.1.1',
    etapes: [
      'Ouvre l’interface de la box (192.168.1.1) ; l’identifiant est « admin », le mot de passe est imprimé sur l’étiquette de la box.',
      'Onglet « Réseau », puis « DHCP ».',
      'Dans la section « Adresses statiques », ajoute ce PC : son adresse MAC et son adresse IP (encadré « Ce PC »).',
      'Valide.',
    ],
    astuce:
      'Les menus varient selon le modèle de box SFR : si tu ne trouves pas « Adresses statiques », cherche « DHCP » ou « IP fixe », ou appelle l’assistance SFR.',
  },
  {
    id: 'autre',
    nom: 'Autre box',
    etapes: [
      'Ouvre l’interface de ta box ou de ton routeur : souvent 192.168.1.1 ou 192.168.0.1 (l’adresse et le mot de passe sont en général sur l’étiquette).',
      'Cherche la partie « DHCP » ou « Réseau local », puis une option nommée « réservation », « bail statique », « bail permanent » ou « IP fixe ».',
      'Associe l’adresse MAC de ce PC à son adresse IP actuelle (encadré « Ce PC »), puis enregistre.',
    ],
    astuce:
      'La notice ou l’aide en ligne de ton fournisseur d’accès décrit cette option sous le nom « attribuer une adresse IP fixe à un appareil ».',
  },
];

/** Les deux remarques qui valent pour toutes les box. */
export const NOTES_DES_BOXES = [
  'En Wi-Fi : si Windows utilise une « adresse matérielle aléatoire » pour ton réseau, l’adresse MAC peut changer et la réservation ne marche plus. Dans Paramètres → Réseau et Internet → Wi-Fi → ton réseau, laisse ce réglage désactivé. Un câble Ethernet évite le souci.',
  'Ensuite, redémarre le PC : il doit retrouver la même adresse IP. Aria vérifie de toute façon toutes les 10 minutes que ton domaine pointe bien dessus.',
] as const;

export const boxDeId = (id: string): Box | undefined => BOXES.find((b) => b.id === id);
