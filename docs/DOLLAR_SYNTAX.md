# La syntaxe `$` : référence

`$.nœud.propriété` est le sucre du macro `rml!` pour lire, écrire et suivre les propriétés
des nœuds. Le macro le transforme, à la compilation, en appels du moteur
(`engine.get_number_property_of_node(…)`, `engine.assign_property_of_node(…)`…). Ce
document recense tout ce qu'il permet, d'après le code (`rml_macros/src/format.rs`) et les
tests ; état du 2026-12-23.

## 1. Où il s'écrit

| Contexte | Exemple | Effet de `$` |
|---|---|---|
| Valeur de propriété (binding) | `width: $.root.w * 2.0` ou `width: { $.root.w * 2.0 }` | les lectures deviennent des dépendances, suivies à l'exécution |
| Handler | `on_click: $.root.count += 1.0` | lecture et écriture, sans dépendance |
| `on_<prop>_changed`, `on_<signal>`, `on_ready` | `on_value_changed: { … }` | idem |
| `fn` RML | `fn reset() { $.root.count = 0.0; }` | idem ; la fonction reçoit `engine` |
| `run` d'un ThreadRunner | `run: { $.job.result = "ok".into(); Ok(()) }` | analyse à part : propriétés `mutex`, signaux, modèles partagés (§9) |
| Closure de binding à l'exécution | `engine.bind_property_of_node("box", "width", \|engine\| ($.root.w * 2.0).into())` | comme un binding |
| Fichier de composant | `$.root_slider.value = v;` | comme ailleurs, mais une affectation garde le binding (§4) |

Pas dans `animate` : `animate width: 200` prend un nom de propriété, `animate $.this.width` est
une erreur de compilation.

## 2. Désigner un nœud

### Par son id

`$.status.value` : le nœud d'id `status`. Les ids du moteur sont uniques dans tout
l'arbre, composants développés compris.

### Mots réservés

- `$.this` : le nœud où le code est écrit (pour une propriété ou un handler, ce nœud ; dans
  une `fn` de composant, l'instance). Dans une `fn` du fichier `rml!` (globale), `$.this` est
  une erreur de compilation : nommer le nœud.
- `$.parent` : le parent du nœud où le code est écrit.

### Chemins dans l'arbre

- `$.root.p.status.value`, `$.p.status.value` : `status` est le nœud **sous** `p` qui porte
  ce nom, à n'importe quelle profondeur ; les Row, Column et nœuds sans id intermédiaires
  n'apparaissent pas dans le chemin.
- `parent` remonte d'un nœud n'importe où dans un chemin : `$.root.n1.n2.parent.n3.value`,
  `$.this.n5.parent.parent.n0.value`. `$.root.parent` est une erreur (la racine n'a pas de
  parent). `this` ne peut que commencer un chemin.
- **Règle stricte** : `$.a.b` est une erreur dès que deux nœuds `b` sont sous `a`, quelle que
  soit leur profondeur, sauf si l'un contient l'autre (`a { b { b } }` : l'extérieur ;
  `$.a.b.b` : l'intérieur). Le message propose pour chacun un chemin par un ancêtre nommé,
  sinon son id, sinon de donner un id aux conteneurs.

### Le même id dans plusieurs branches

Dans le fichier `rml!`, un id peut être écrit dans des branches différentes (pas entre
frères) : `p { status }` et `q { status }`. Le moteur les nomme `p_status` et `q_status`
(id de l'ancêtre nommé le plus proche ; `_2`… si c'est pris).

- `$.p.status` et `$.q.status` les distinguent.
- `$.status` seul est le plus proche du code : dans le nœud où il est écrit ou sous lui,
  sinon sous son parent, etc. Deux aussi proches : erreur, qui propose les chemins.
- Les chaînes écrites à la main (`emit(engine, "status", …)`, `engine.get_node_id("status")`)
  prennent l'id du moteur (`"p_status"`) : le renommage ne concerne que `$`.
- Dans les fichiers de composants, la règle du préfixe reste (ci-dessous).

### Dans une instance de composant

Les ids d'un composant commencent par l'id de sa racine (`root_btn_template_icon` dans
`Button.rml`) ; chaque instance remplace ce préfixe par son id (`b1_icon` dans
`Button { id: b1 }`).

- Depuis l'extérieur : `$.b1.icon.tint` trouve le nœud `icon` du composant, où qu'il soit
  dans le composant. `$.b1_icon.tint` (l'id du moteur) marche aussi.
- `$.icon` seul ne cherche pas dans les instances.
- Dans le composant : `$.root_btn_template.x` (l'id écrit, renommé pour chaque instance) ou
  `$.this.x`.
- Rien n'est privé : l'utilisateur lit et écrit toute propriété et tout nœud interne
  (`$.list.vsb.value`, `$.list._total_rows`) ; le `_` n'est qu'une convention.
- À l'inverse, un composant peut lire un nœud de l'application par son id (`$.root.x`), s'il
  le connaît.

### Propriété ou nœud du même nom

Une propriété passe avant un nœud du même nom (`$.p.body` : la propriété `body` de `p`, même
s'il y a un nœud `p_body`), **sauf** si ce qui suit est une propriété ou un nœud du nœud :
Button a une propriété `icon` (le nom de l'icône) et un nœud `icon`.

- `$.b1.icon`, `$.b1.icon.clone()`, `$.b1.icon.len()` : la propriété.
- `$.b1.icon.tint` : le nœud (`tint` est une propriété de l'Icon).
- `$.b1.color.r` : le champ `r` de la couleur (pas de nœud `color`).

`model`, `childrens` et `flat_childrens` ne sont jamais pris pour des nœuds.

## 3. Lire

`$.n.prop` donne la valeur typée selon la déclaration de la propriété :

| Type | Valeur Rust | Défaut si absente |
|---|---|---|
| `number` | `f32` | `0.0` |
| `string` | `String` (possédée : `.clone()` est inutile) | `""` |
| `bool` | `bool` | `false` |
| `color` | `Color` (macroquad) | `RED` |

- Les propriétés par défaut des types (`width`, `x`, `visible`, `text`…) et les propriétés
  numériques optionnelles (`radius`, `opacity`, `max_width`…) sont typées.
- Une propriété déclarée sans type (`size: 4` sur un nœud qui ne la connaît pas) est une
  erreur : la déclarer avec son type (`number size: 4`). Un nom mal écrit est une erreur
  avec suggestion (« did you mean `width`? »).
- Dans un binding, chaque lecture est une dépendance. Un nœud absent (pas encore créé par
  un Loader ou un Repeater) donne la valeur par défaut, et le binding est réévalué quand le
  nœud apparaît.

### Propriétés virtuelles

| Forme | Valeur |
|---|---|
| `$.n.id` | l'id du nœud (celui de la ligne dans un délégué de Repeater) |
| `$.n.children_count` | nombre d'enfants |
| `$.n.flat_children_count` | idem, les items des Repeaters comptés à la place du Repeater |
| `$.n.childrens[i].prop` | propriété du i-ème enfant (type pris sur le premier enfant) ; lecture et écriture |
| `$.n.childrens[i].id` | id du i-ème enfant |
| `$.n.flat_childrens[i].prop` / `.id` | idem, les items des Repeaters à plat |

La liste des enfants lue par `childrens[i]` est une dépendance : le binding suit les ajouts
et les suppressions.

### Palette

`$.palette_color("name", fallback)`, `$.palette_number(…)`, `$.palette_string(…)`,
`$.palette_bool(…)` : les valeurs du thème (`Palette.rml`), suivies par les bindings.

## 4. Écrire

| Forme | Types |
|---|---|
| `$.n.prop = valeur;` | tous |
| `$.n.prop += v;` | number ; string (concaténation) |
| `$.n.prop -= v;`, `*= v;`, `/= v;` | number |
| `$.n.childrens[i].prop = v;`, `+= v;`… | comme ci-dessus |
| `$.repeater.model.role = v;` | la propriété `role` de l'item (pas le modèle, §7) |

- La valeur va jusqu'au `;` (ou la fin du bloc) ; elle peut contenir d'autres `$`.
- `number` : tout nombre de Rust (`5`, `2.5`, un `usize`, un `&i32`…), converti en `f32`.
  Un `bool` ou un texte est une erreur (« a `number` property takes a number, not `&str` »).
- `string` : du texte (`&str`, `String`, `&String`, `char`, `Cow<str>`…). Un nombre est une
  erreur (« a `string` property takes text, not `{float}` ») : écrire `x.to_string()` ou
  `format!(…)`.
- `color` : un `Color` (`RED`, `Color::from_rgba(…)`).
- Une propriété animée (`animate width: 200`) s'anime aussi quand on l'écrit avec `$`.

### Affectation et binding (comme QML)

- Une affectation écrite dans le code RML **retire le binding** de la propriété
  (`assign_property_of_node`) : `width: $.root.w` puis `$.box.width = 50.0;` laisse
  `width` à 50, qui ne suit plus `w`.
- Les affectations écrites **dans un fichier de composant gardent le binding**
  (`set_property_of_node`) : un Slider qui bouge ne retire pas le binding que son
  utilisateur a mis sur `value`.
- Les setters du moteur appelés depuis Rust (`engine.set_property_of_node`) gardent le
  binding.
- Pour remettre un binding : `engine.bind_property_of_node("box", "width", |engine| …)`
  (`$` utilisable dans la closure) ; pour l'enlever : `engine.unbind_property_of_node`.

## 5. Appeler

| Forme | Appel généré |
|---|---|
| `$.n.f(args)` où `f` est une `fn` du composant dont `n` est une instance | `n_f(engine, args)` |
| `$.n.f(args)` où `f` est une `fn` globale (fichier `rml!`) | `f(engine, args)` ou `f(args)` si elle n'utilise ni `$` ni `engine` |
| `$.n.signal()` (signal déclaré `signal clicked`) | émet le signal : `emit(engine, "n", "clicked")` |
| `$.job.start()`, `$.job.cancel()` (ThreadRunner) | `job_start(engine)`, `job_cancel(engine)` |

- Une `fn` du fichier `rml!` s'appelle par le nœud où elle est écrite (`fn send` dans
  `form` : `$.form.send()`), ou la racine si ce nœud n'a pas d'id. Par un autre nœud, c'est
  une erreur (« `send` is not a fn of `other`: it is written in `form` »). Le nom nu
  `send()` marche partout (le macro ajoute `engine` si besoin).
- Un nom qui n'est ni une propriété ni une `fn` connue devient `n_nom(engine, …)` : une
  faute donne une erreur Rust sur `n_nom` introuvable.

## 6. Modèles de table (`$.modèle.méthode(…)`)

Quand `modèle` n'est l'id d'aucun nœud, c'est le nom d'un modèle attaché par
`engine.attach_table_model("tasks", …)`. Modèles à une colonne (la colonne 0).

| Forme | Effet |
|---|---|
| `$.tasks.add("role", v, "role2", v2, …)` | ajoute une ligne à la fin (refusée par le modèle : rien) |
| `$.tasks.get(row, "role")` | lit un rôle, typé par la déclaration `model.role: type` d'une vue (ListView, Repeater) ; sans déclaration : erreur, qui renvoie à `engine.model_get_cell` |
| `$.tasks.set(row, "role", v)` | écrit dans le modèle, **sans prévenir les vues** : appeler `notify` |
| `$.tasks.notify(row)` | les vues relisent cette ligne |
| `$.tasks.remove(row)` | supprime la ligne |
| `$.tasks.row_count()` | nombre de lignes |

- Une ligne est un nombre RML ; une ligne négative (le `-1` de « aucune ») ne désigne aucune
  ligne, et le moteur ignore une ligne hors du modèle.
- `get` et `row_count` dans un binding le font suivre le modèle.
- Un nœud du même nom a la priorité : `$.row.add()` appelle la `fn` `add` du nœud `row`.
- Mauvais nombre d'arguments : erreur qui montre la bonne forme.

### Modèles partagés avec les threads

Pour un modèle attaché par `engine.attach_shared_model`, en plus des méthodes ci-dessus :
`$.days.lock::<Days>()` (le verrou et le modèle lui-même, publiés à la libération) et
`$.days.replace(modèle)`.

## 7. Repeater, ListView, TableView

- Dans le délégué, `$.item.x` (l'id du délégué) désigne **l'item de la ligne**
  (`item_0`, `item_1`…), y compris dans les handlers et les bindings. `$.item.index` et
  `$.item.row` donnent sa place.
- `$.list.model.label` (ou `$.rep.model.role`) lit le rôle `label` de la ligne, déclaré sur
  la vue (`model.label: string`) ; l'écrire change la propriété de l'item, pas le modèle
  (passer par `$.modèle.set` puis `notify`).
- Repeaters imbriqués : `$.row.base` dans le délégué intérieur désigne la ligne extérieure
  qui le contient (items `cell_0_2`, `dot_0_2_1`…).
- Une `fn` d'un composant placé dans le délégué agit sur l'item où elle est appelée :
  `$.cell_counter.bump()` dans la ligne 1 change `cell_counter_1` (la `fn` reçoit l'id de
  l'item). Repeaters imbriqués compris : depuis un item intérieur, `$.cell_counter.bump()`
  agit sur le compteur de la ligne extérieure qui le contient.
- Depuis l'extérieur du délégué, un nœud du délégué est une erreur de compilation (il y en
  a un par item) : lire un item par sa place, `$.rep.childrens[i].prop`, ou le modèle,
  `$.modèle.get(i, "role")`. Même chose pour appeler une `fn` d'un composant du délégué, et
  pour `$.rep.model.role` (ListView, TableView comprises), qui n'a de sens que dans le
  délégué. `$.list.model` seul reste la propriété `model` (le nom du modèle).
- Limite : un handler d'un délégué ne peut pas capturer une variable locale de `main` (E0434) : le
    code du délégué est une `fn`. Même chose dans un Loader et dans une `fn` RML.

## 8. Loader

Les nœuds de la page d'un Loader n'existent que pendant qu'il est `active`. Les lire avant
donne les valeurs par défaut ; les bindings qui les lisent sont réévalués à leur création.
Appeler une `fn` d'un composant de la page non chargée le signale sur stderr.

## 9. Dans le `run` d'un ThreadRunner

Le `run` tourne dans un autre thread, sans `engine` (`engine` y est une erreur de
compilation). Le macro y reconnaît :

| Forme | Effet |
|---|---|
| `$.n.prop` | lecture d'une propriété **`mutex`** (`mutex number value: 0`) ; une autre propriété est une erreur |
| `$.n.prop = v;`, `+= v;`… | écriture ; l'interface la copie à sa frame suivante, ses watchers voient chaque valeur |
| `$.n.prop.lock()` | le verrou de la propriété (lire et écrire sans qu'un autre écrive entre les deux) |
| `$.n.signal()` | émet le signal, traité dans le thread de l'interface |
| `$.job.cancelled()` | le travail a-t-il été annulé ? |
| `$.job.wait()`, `$.job.wait_timeout(ms)` | dort jusqu'au prochain changement d'une propriété `mutex` (de n'importe quel nœud, par n'importe quel thread) ou l'annulation ; `false` si annulé ; aucun changement n'est manqué |
| `$.modèle.add/get/set/remove/notify/row_count/lock::<M>()/replace(m)` | modèle partagé |

- Les chemins marchent aussi : `$.root.p.status.value = 5.0;`.
- Une `fn` RML qui utilise le moteur ne peut pas être appelée dans `run` (erreur).
- Une propriété `mutex` est un état, pas une file : deux écritures dans la même frame, l'interface
  ne copie que la valeur courante.
- Pas de ThreadRunner dans le délégué d'un Repeater (erreur de compilation).

Voir `docs/THREADS.md`.

## 10. Erreurs de compilation

| Cas | Message (résumé) |
|---|---|
| nœud inconnu | « unknown node `stauts` … did you mean `status`? » |
| propriété inconnue | « `p` has no property `widht` … did you mean `width`? » |
| propriété sans type | « … declared without a type: the `$` syntax needs one » |
| nœud mal écrit dans un chemin | « `p` has no property `headr`, and no node `headr` under it — did you mean `header`? » |
| chemin ambigu | « `a.b` names several nodes: write the path of the one you mean (`$.x.b`, `$.y.b`) » |
| parent de la racine | « `root` has no parent: it is the root » |
| `$.this` dans une `fn` globale | « … in a fn, name the node » |
| mauvaise forme de méthode de modèle | « expected `$.tasks.get(row, "role")` » |
| `engine` ou propriété non `mutex` dans `run` | message qui explique ce que `run` peut faire |
| texte dans un `number`, nombre dans un `string` | « a `number` property takes a number, not `&str` », « a `string` property takes text… » |
| `fn` appelée par un autre nœud | « `send` is not a fn of `other`: it is written in `form`… » |
| nœud d'un délégué lu depuis l'extérieur | « `cell` is in the delegate of the Repeater `rep`… one per item… » |
| `$.rep.model.role` hors du délégué | « … is the role of the item the code is in… `$.model_name.get(i, "role")` » |


## 11. Ce que `$` ne fait pas

- Pas de `$` dans `animate`, ni dans les noms de propriétés ou de handlers.
- Pas d'accès par nom calculé (`$.[name]`) : passer par `engine.get_…_property_of_node(&id, …)`.
- Pas de syntaxe `$` pour créer un binding à l'exécution (le `Qt.binding` de QML) : l'API
  `engine.bind_property_of_node` le fait.
- Pas de propriétés de type tableau ou structure : nombres, chaînes, booléens, couleurs ;
  une donnée structurée passe par un modèle ou du texte.
- Pas d'encapsulation des composants (§2).
