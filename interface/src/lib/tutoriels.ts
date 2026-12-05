// Les tutoriels des fournisseurs DNS : où créer le jeton, et avec quels droits. Les textes sont ceux de la 0.8.x,
// que les utilisateurs ont suivis. Les champs de chaque fournisseur, eux, viennent du Rust (`listeDesFournisseurs`).

export interface Etape {
  texte: string;
  lien?: string;
}

export interface Tutoriel {
  /** Une phrase qui dit pour qui est ce fournisseur. */
  resume: string;
  etapes: Etape[];
  note?: string;
}

export const LIEN_OVH_CLES =
  'https://api.eu.ovhcloud.com/createToken/?GET=/domain/zone/*&POST=/domain/zone/*&PUT=/domain/zone/*&DELETE=/domain/zone/*';

export const TUTORIELS: Record<string, Tutoriel> = {
  duckdns: {
    resume: 'Gratuit, sans nom de domaine à acheter : un sous-domaine en .duckdns.org en deux minutes.',
    etapes: [
      {
        texte:
          'Ouvre duckdns.org et connecte-toi avec un des comptes proposés en haut de la page (GitHub, Google, Reddit…). Aucun compte DuckDNS à créer.',
        lien: 'https://www.duckdns.org',
      },
      {
        texte:
          'Dans le champ « sub domain », saisis le nom de ton choix (par exemple « exemple ») puis clique sur « add domain ». Ton domaine devient exemple.duckdns.org.',
      },
      {
        texte:
          'Recopie le « token » affiché en haut de la page : c’est le jeton à saisir dans le formulaire. Garde-le pour toi, il permet de modifier ton domaine.',
      },
    ],
  },
  cloudflare: {
    resume: 'Pour un nom de domaine à toi dont le DNS est géré par Cloudflare (l’offre gratuite suffit).',
    etapes: [
      {
        texte:
          'Ton domaine doit déjà utiliser les serveurs DNS de Cloudflare (il apparaît comme « Active » dans ton tableau de bord).',
      },
      {
        texte: 'Ouvre la page des jetons : My Profile → API Tokens, puis « Create Token ».',
        lien: 'https://dash.cloudflare.com/profile/api-tokens',
      },
      {
        texte:
          'Choisis le modèle « Edit zone DNS ». Dans « Permissions », garde Zone · DNS · Edit et ajoute une ligne Zone · Zone · Read (Aria Vault en a besoin pour trouver ta zone).',
      },
      {
        texte:
          'Dans « Zone Resources », choisis Include · Specific zone · ton domaine : le jeton ne pourra toucher à rien d’autre.',
      },
      {
        texte:
          '« Continue to summary » puis « Create Token ». Copie le jeton tout de suite : Cloudflare ne l’affiche qu’une fois.',
      },
    ],
  },
  ovh: {
    resume: 'Pour un nom de domaine à toi dont la zone DNS est hébergée chez OVHcloud.',
    etapes: [
      {
        texte:
          'Ta zone DNS doit être chez OVHcloud : ton domaine apparaît dans « Web Cloud → Noms de domaine » avec un onglet « Zone DNS ».',
      },
      {
        texte:
          'Ouvre la page de création de clés d’API de ta région (le lien est celui de l’Europe, il préremplit les droits nécessaires) et connecte-toi.',
        lien: LIEN_OVH_CLES,
      },
      {
        texte:
          'Donne un nom (« Aria Vault ») et une description, puis choisis la validité « Unlimited » : sinon les clés expirent et le certificat ne se renouvelle plus.',
      },
      {
        texte:
          'Vérifie les droits : GET, POST, PUT et DELETE sur /domain/zone/*. Si le formulaire est vide, ajoute ces quatre lignes à la main.',
      },
      {
        texte:
          'Clique sur « Create keys » et recopie les trois valeurs : Application key, Application secret et Consumer key.',
      },
    ],
    note: 'Compte OVHcloud Canada ou États-Unis : choisis la région ovh-ca ou ovh-us, et crée les clés sur api.ca.ovhcloud.com ou api.us.ovhcloud.com.',
  },
  desec: {
    resume: 'Hébergeur DNS gratuit et associatif : ton propre domaine, ou un sous-domaine gratuit en .dedyn.io.',
    etapes: [
      {
        texte:
          'Crée un compte sur desec.io. À l’inscription, tu peux demander un domaine gratuit en .dedyn.io, ou ajouter ensuite ton propre domaine (en le faisant pointer vers les serveurs de deSEC).',
        lien: 'https://desec.io',
      },
      {
        texte:
          'Une fois connecté, ouvre « Token Management » et crée un nouveau jeton (bouton +), nommé par exemple « Aria Vault ». Il n’a pas besoin du droit de gérer les autres jetons.',
      },
      { texte: 'Copie le jeton tout de suite : deSEC ne le montre qu’une fois.' },
    ],
    note: 'deSEC impose un cache d’une heure : un changement de zone peut mettre jusqu’à une heure à se voir.',
  },
};
