# Ghom Projects : spécification V1

Application de bureau open source (MIT) pour Windows, macOS et Linux. Elle réunit les projets, leurs worktrees
et leurs agents de code. Git y est visible d'un coup d'œil, sans chercher à remplacer un client git complet.

Les points marqués **(défaut)** n'ont pas été discutés : ce sont des propositions à corriger si besoin.

## 1. Socle technique

- Tauri 2, backend Rust, front TypeScript avec Svelte 5 **(défaut)**.
- Terminal : xterm.js, relié à `portable-pty`. Éditeur : CodeMirror 6 **(défaut)**.
- Git : appels au binaire `git`, pour réutiliser les identifiants, hooks et worktrees de l'utilisateur **(défaut)**.
- Stockage : configuration en TOML, état et sessions en SQLite **(défaut)**.
- Interface en français et en anglais, thème sombre par défaut **(défaut)**.

## 2. Interface

### Onglet Home

Toujours présent. Une recherche et trois listes sans doublons (rapprochement par URL du remote) :

1. projets déjà ouverts ;
2. dépôts git trouvés dans le ou les dossiers du workspace ;
3. dépôts GitHub du compte connecté. S'ils ne sont pas présents localement, un clic les clone dans le workspace.

GitHub : session du CLI `gh` si elle existe, sinon connexion par code dans le navigateur, avec jeton stocké dans
le trousseau du système.

### Onglet Ordinateur

Toujours présent, à côté de Home : des conversations avec les agents hors de tout projet (diagnostic ou réparation du système, fichiers téléchargés). Elles démarrent dans le dossier personnel, sans graphe ni worktree, avec le même relais et les mêmes ordres de préférence globaux. La confiance est demandée une fois, séparément des projets. Ces conversations restent sur cet ordinateur : elles ne vont pas dans le dossier partagé.

### Onglet projet

Un onglet par projet en cours, restauré au lancement. Trois colonnes, style Discord, les deux panneaux de côté ajustables (largeur retenue sur chaque ordinateur) :

- **Gauche** : les worktrees, et sous chacun ses agents avec leur état (travaille, attend, quota atteint, arrêté).
- **Centre** : sous-onglets terminal d'agent, fichier ou diff.
- **Droite** : graph git repliable.

### Graph git

- Commits, branches, tags, remotes, et HEAD de chaque worktree mis en évidence.
- Changements en cours : première ligne de l'arbre, sans nom, reliée au commit courant.
- Clic sur un commit : détail, diff et copie du SHA. Ctrl ou Maj + clic : sélection de plusieurs commits.
- Actions sur un commit (clic droit) : copies, checkout, branche, tag, worktree, cherry-pick, revert, reset, renommage du message, suppression, merge et rebase.
- Actions sur une sélection : copie des SHA, comparaison, cherry-pick, revert, squash, suppression.
- Stash : création, application, suppression.
- Une opération arrêtée par un conflit affiche un bandeau : fichiers en conflit, continuer, passer ou abandonner.
- Réécrire des commits déjà publiés, ou forcer un push, demande toujours confirmation.
- Push, pull (fast-forward uniquement **(défaut)**), fetch.

### Thème

- Huit thèmes, dont deux clairs et un très contrasté. Les couleurs modifiées sont gardées pour chaque thème.
- Réglages : couleurs, polices de l'interface et du code, tailles, espacements, arrondis, fond d'écran (opacité et flou).
- Enregistré dans `theme.toml`, à part des réglages, avec une copie de l'image. Avec un dossier partagé, les deux suivent sur les autres ordinateurs.

## 3. Worktrees

- Créés dans `<projet>.worktrees/<branche>`, chemin modifiable. Les worktrees existants sont détectés où qu'ils soient.
- Un agent se lance dans le worktree sélectionné ou dans un nouveau.
- Plusieurs agents peuvent partager un worktree, avec un avertissement.
- Suppression confirmée, et signalement des changements non commités ou non poussés.

## 4. Agents

### Principe

Le code ne connaît aucun agent par son nom. agy, Claude Code et Codex sont des définitions livrées avec
l'application, au même format que celles de l'utilisateur. Une définition s'ajoute par fichier TOML ou par
formulaire dans les paramètres, et se recharge à chaud.

### Définition

Les définitions fournies (`crates/core/agents/*.toml`) font référence. Forme générale :

```toml
schema = 1
id = "mon-agent"
name = "Mon agent"
color = "#5865f2"                 # facultatif, pour le reconnaître dans l'interface

[launch]
command = ["mon-agent"]
skip_permissions_args = ["--dangerously-skip-permissions"]  # obligatoire
prompt_args = ["{prompt}"]
model_args = ["--model", "{model}"]
session_args = ["--session-id", "{session_id}"]   # si l'agent accepte un ID imposé
mouse_env = { MON_AGENT_MOUSE = "1" }             # active la souris ; décochable dans les paramètres

[trust]                         # menu « faire confiance à ce dossier »
pattern = 'Trust this folder\?'
selected = '(?m)^\s*> Yes'      # la bonne ligne est sélectionnée
next = "\u001b[B"               # touche pour passer à la ligne suivante
accept = "\r"

[resume]
args = ["--resume", "{session_id}"]

[discover]                      # ID de session, si l'agent le choisit lui-même
log_args = ["--log-file", "{log_file}"]
pattern = 'Created conversation (?P<id>[0-9a-f-]{36})'

[transcript]                    # historique et fin de tour, lus dans le JSONL de l'agent
glob = "~/.mon-agent/sessions/{session_id}.jsonl"

[[transcript.rules]]            # événements : user, assistant, turn_end, exhausted
event = "assistant"
when = { "/type" = "assistant" }
text = "/message/content"

[quota]
command = ["./quota.sh"]        # facultatif
exhausted_patterns = ["limit reached"]
reset_pattern = 'resets at (?P<reset>.+)'
retry_after_secs = 1800         # si l'heure de recharge est inconnue

[models]                        # tout est facultatif
low = "petit-modele"            # équivalents d'un agent à l'autre
medium = "modele-moyen"
high = "grand-modele"
others = ["modele-special"]     # autres modèles à proposer
list_command = ["mon-agent", "models"]                 # liste complète, demandée à l'agent
list_pattern = '(?m)^(?P<id>\S+)\t(?P<name>.+)$'
switch = ["/model {model}", "\r"]                      # touches ; sans elles, la session est reprise

[headless]                      # une question, une réponse : complétion, message de commit
command = ["mon-agent", "-p", "{prompt}", "--model", "{model}"]   # le modèle low, sauf autre choix
timeout_secs = 10
```

- Toute commande peut être un script qui renvoie du JSON normalisé. Exemple pour le quota :
  `{"exhausted": true, "resets_at": "2027-01-01T12:00:00Z", "remaining_percent": 0}`.
- Commandes lancées comme listes d'arguments, sans shell : aucune injection par un prompt ou un nom de branche.
- Un bouton « Tester » vérifie chaque capacité. Une capacité absente désactive seulement la fonction concernée.
- Une définition exécute du code : seules celles du dossier de configuration de l'utilisateur sont chargées, jamais
  celles d'un dépôt cloné.

### Lancement

Un bouton lance l'agent préféré, un menu permet d'en choisir un autre. Les arguments « skip permissions » sont
**toujours** ajoutés. Une définition sans `skip_permissions_args` est refusée.

Les agents demandent malgré tout s'ils peuvent faire confiance à un nouveau dossier. L'application pose la question
une seule fois par projet, puis répond à leur place. Sans cet accord, la question de l'agent reste affichée.

Tant qu'un agent tourne dans le worktree affiché, le bouton devient « Stopper X ». La conversation reste là, prête à
être reprise. Le menu permet toujours de lancer un autre agent.

### Modèles

Un modèle se choisit par niveau (`low`, `medium`, `high`), dans la liste de l'agent, ou par son nom exact : dans les
ordres de préférence, au lancement (niveau) et pendant la conversation.

- **Relais** : l'agent suivant prend le même niveau. Un modèle sans niveau connu n'a pas d'équivalent : l'agent suivant
  prend alors son modèle par défaut. Un modèle fixé dans l'ordre de préférence l'emporte toujours.
- **Changement en cours de route** : appliqué à la fin du tour. L'application tape les touches de `switch` si la
  définition en donne, sinon elle arrête l'agent et reprend sa session avec le nouveau modèle.

### Fermeture

Quitter arrête les agents, après confirmation si l'un d'eux travaille. À la réouverture, chaque conversation est
reprise par son ID.

## 5. Quotas et relais

1. **Détection** : commande de quota si elle existe, sinon motifs dans la sortie du terminal.
2. **Relais immédiat** : le premier agent disponible de la liste démarre dans le même worktree, avec la demande en
   cours, un condensé de l'historique et l'état git (branche, diff). Une notification prévient l'utilisateur.
3. **Condensé** : produit localement depuis l'historique, car l'agent épuisé ne peut plus résumer.
4. **Retour** : quand l'agent préféré est rechargé, le retour a lieu à la fin du tour en cours. Il reprend sa
   session d'origine avec un résumé de ce qui a été fait entre-temps.
5. **Tous épuisés** : la conversation attend la première recharge, et l'heure prévue est affichée.

L'interface montre une seule conversation continue, avec un repère à chaque changement d'agent.

Ordres de fallback : un pour les conversations, un pour la complétion. Ils sont globaux, remplaçables par projet,
et le modèle se choisit à chaque entrée.

## 6. Éditeur et complétion

- Arborescence, édition, coloration, recherche, sauvegarde, et rechargement si un agent modifie le fichier.
  En cas de modifications des deux côtés, l'utilisateur choisit : rien n'est écrasé en silence.
- Pas de serveur de langage en V1 **(défaut)**.
- La complétion part **à chaque retour à la ligne**, et sur raccourci. Elle utilise le modèle `low` de l'agent
  choisi, sauf autre choix, en mode non interactif, et propose les lignes suivantes en texte fantôme.
- Une nouvelle frappe annule la requête en cours. Une seule requête à la fois.
- Portée de l'acceptation : **mot suivant → première ligne → tout**, avec la molette sur la suggestion ou
  `Ctrl+↓` / `Ctrl+↑`. La partie retenue est mise en évidence.
- `Tab` accepte, `Échap` rejette. Portée initiale : première ligne **(défaut)**.
- Les fichiers ignorés par git et les `.env` ne sont jamais envoyés **(défaut)**.
- Interrupteur visible dans l'éditeur, car chaque retour à la ligne consomme du quota.

### Message de commit

Un bouton de l'onglet Modifications fait écrire le message par le modèle `low` de l'agent en cours, d'après les fichiers
cochés et le style des derniers commits. Les agents de la complétion prennent la suite s'il échoue. Le contenu des
`.env` n'est jamais envoyé. L'utilisateur relit, puis commite.

## 7. Distribution

- GitHub Actions : `.deb`, `.rpm`, AppImage, `.dmg` (Intel et Apple Silicon), `.msi`.
- Releases GitHub avec mise à jour intégrée. Un bouton télécharge, vérifie la signature,
  installe et redémarre, pour tous les paquets ; deb et rpm demandent le mot de passe administrateur. Recherche au
  démarrage, toutes les 6 heures, et à la demande dans les réglages.
- Pas de certificats payants : avertissement à l'installation sous Windows et macOS.

## 8. Ordre de construction

La V1 sort complète. L'ordre interne traite d'abord ce qui est incertain :

1. Prototype : terminal intégré, définition d'agent, détection de quota, fin de tour et relais.
2. Socle : fenêtre, onglets, Home, workspace, GitHub.
3. Worktrees, graph et actions git.
4. Agents complets : paramètres, reprise, relais et retour.
5. Éditeur et complétion.
6. Paquets, mise à jour, tests sur les trois systèmes.

## 9. Risques

Levés par le prototype (Linux) :

- **Lecture des quotas** : commande exploitable pour agy et Claude Code.
- **Fin de tour** : lue dans l'historique JSONL des agents, pas dans le terminal.
- **Latence de complétion** : 2,1 s mesurées une fois avec Claude Haiku.
- **Relais** : Claude → agy → retour dans la même session Claude, avec un épuisement simulé.
- **Changement de session dans l'agent** (`/clear`) : suivi pour Claude Code.
- **Codex** 0.180 : quota réel, lancement sans permissions, fin de tour, reprise après redémarrage et complétion avec `gpt-6-luna`.
- **Mise à jour intégrée** : AppImage et rpm (Fedora 45, en conteneur) mis à jour depuis la release GitHub, par le bouton. Fedora refuse un rpm sans signature interne : l'application l'installe avec `--nosignature`, après avoir vérifié celle de la release.

Encore ouverts :

- **Épuisement réel** : jamais rencontré pendant les essais.
- **Autorisation GitHub par code** : l'OAuth App existe et GitHub délivre bien un code. L'accord final, puis la liste des dépôts et le clone avec ce jeton, n'ont été testés que sur un serveur local.
- **Windows et macOS** : compilés et testés par la CI, jamais essayés à la main. Sous Windows, les agents installés par npm sont des fichiers `.cmd` : leur lancement est à vérifier en premier.
- **Clé de signature des mises à jour** : `~/.tauri/ghom-projects.key`, hors du dépôt. Perdue, les applications installées ne pourront plus se mettre à jour.
- **Adresse des mises à jour** : `GhomKrosmonaute/projects`. Renommer le dépôt après la première version couperait les mises à jour.
