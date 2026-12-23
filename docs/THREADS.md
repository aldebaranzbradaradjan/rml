# Threads dans RML : état des lieux et pistes

Notes du 2026-12-17 (état des lieux, mesures, pistes). **Mise à jour du 2026-12-20** : la piste 1 est
implémentée, sous une autre forme que celle esquissée ici au départ : voir
[ThreadRunner et propriétés `mutex`](#threadrunner-et-propriétés-mutex-implémenté).

## En bref

- Tout le moteur tourne sur un seul thread.
- Pour une UI classique, le paralléliser rapporte peu : le premier coût CPU est le texte.
- Le plus utile serait de ne jamais bloquer l'UI (travail en arrière-plan), puis d'accélérer le texte.
- Une app peut threader son travail avec un `ThreadRunner` et des propriétés `mutex` (implémenté, voir plus bas),
  ou à la main avec un canal.

## État actuel

- **Frame**, en série : `process_events` (événements, callbacks et bindings, animations, timers) → `draw_root`
  (mise en page, liste de dessin, dessin) → `next_frame`. Un handler ou un `data()` de modèle lent fige la fenêtre.
- **Entrée depuis un autre thread** : seulement par les ThreadRunners et les propriétés `mutex` (2026-12-20).
- **`RmlEngine` n'est pas `Send`** : seul blocage, `Box<dyn RmlTableModel>` (`rml_core/src/model.rs`).
- **`RmlEngine` n'est pas `Sync`** : le même trait, plus `frames: RefCell` et `depth: Cell` de `Bindings`
  (`rml_core/src/binding.rs`), qui notent ce que lit un binding.
- **Les bindings sont des `Fn(&mut RmlEngine)`** : deux bindings ne peuvent pas s'évaluer en même temps. C'est le
  vrai verrou. Les callbacks et les bindings sont déjà `Send + Sync`.
- **macroquad** : le dessin doit se faire sur son thread (`same_thread`), comme la mesure du texte avec sa police
  par défaut. Une `Font` chargée est `Send`, mais ses glyphes et son atlas sont derrière des `Mutex`.
- **Timetracker** : lit et écrit ses fichiers sur le thread de l'UI (`tab_file.rs`, `times.rs`, `dates.rs`).

## Mesures

Ryzen 7 3700X (8 cœurs, 16 threads), release, médianes. Bancs jetables, sur une copie de `rml_core`, avec rayon.

### Bindings

Prototype : une vague de bindings évaluée en parallèle avec `&RmlEngine` (dépendances notées par thread), puis les
résultats écrits en série, dans l'ordre. Tous les bindings lisent une propriété partagée qui change.

| Cas | Séquentiel | Parallèle (évaluation + écriture) |
|---|---|---|
| 300 bindings simples | 0,05 ms | 0,05 ms |
| 3 000 simples | 0,6 ms | 0,4 ms (8 threads) |
| 30 000 simples | 12 ms | 3,7 + 3,6 ms (16 threads) |
| 3 000 lourds (environ 7 µs chacun) | 23 ms | 5 ms (16 threads) |
| 30 000 lourds | 230 ms | 19 + 3 ms (16 threads) |

L'écriture en série plafonne le gain quand les bindings sont simples.

### Mise en page (sans texte, tout l'arbre replacé)

| Nœuds | Total | Dont calcul en lecture seule | Ce calcul sur 8 threads |
|---|---|---|---|
| 2 001 | 0,4 ms | 0,2 ms | 0,1 ms |
| 20 001 | 12 ms | 6,6 ms | 1,1 ms |

Soit environ 6,5 ms au mieux à 20 000 nœuds (estimé, pas prototypé) : le banc ignore l'ordre parents → enfants,
qui réduirait encore le gain.

### Dessin et texte (xvfb, une ligne = un rectangle et un texte d'environ 25 caractères)

| | 1 000 lignes | 5 000 lignes |
|---|---|---|
| Mise en page, tous les textes changés | 7 ms | 39 ms |
| Dessin avec les textes | 4,7 ms | 25 ms |
| Dessin sans les textes | 0,13 ms | 0,8 ms |
| Liste de dessin reconstruite | 0,5 ms | 2,9 ms |

- Environ 190 ns par caractère dessiné. Cause probable, non profilée : les verrous et les recherches de glyphes
  de macroquad, à chaque caractère.
- La liste de dessin est reconstruite en entier à chaque changement de propriété, même une couleur : sa clé est
  le compteur `changes`.
- Le GPU n'est pas mesuré : xvfb fait un rendu logiciel.
- Repère : l'exemple des cellules (364 cellules) prend environ 0,3 ms de CPU par frame au repos.

## Threader une partie d'une app aujourd'hui

Le travail part dans un thread ; seul le thread principal touche à `engine`. Schéma compilé et exécuté sans fenêtre,
avec un clic simulé :

```rust
enum Msg { Progress(f32), Done(String) }

fn start(tx: &mpsc::Sender<Msg>) {
    let tx = tx.clone();
    thread::spawn(move || {
        let result = long_work(&tx); // envoie des Msg::Progress
        let _ = tx.send(Msg::Done(result));
    });
}

// Dans rml! :  on_click: { if !$.root.busy { $.root.busy = true; start(&tx); } }

loop {
    while let Ok(msg) = rx.try_recv() {
        match msg {
            Msg::Progress(p) => { engine.set_property_of_node("root", "progress", p.into()); }
            Msg::Done(text) => {
                engine.set_property_of_node("root", "result", text.into());
                engine.set_property_of_node("root", "busy", false.into());
            }
        }
    }
    engine.process_events();
    rml_core::draw::draw_root(&mut engine);
    next_frame().await
}
```

Limites :
- dans un `Loader`, un handler ne peut pas capturer `tx` (E0434, testé) : le macro y génère des `fn`. De même, d'après
  le code généré, dans un `Repeater` ou une `fn` RML. Contournement : `static OnceLock<Sender<Msg>>` ;
- les handlers sont des closures `move` : un clone de `tx` par handler ;
- pour une liste, `attach_table_model` la remet en haut. Pour garder le défilement : données partagées par
  `Arc<Mutex<…>>`, puis `virtual_list_refresh` ou `virtual_grid_refresh` ;
- panic du thread, erreurs et annulation sont à la charge de l'app.

## ThreadRunner et propriétés `mutex` (implémenté)

Implémenté le 2026-12-20 (`rml_core/src/thread.rs`, `rml_macros`, tests `rml_example/tests/thread_tests.rs`).
Un ThreadRunner peut durer : la liaison avec un appareil, de la connexion à la déconnexion.

### Exemple

```rust
ThreadRunner {
    id: radar

    mutex string port
    mutex string state
    mutex string command
    mutex string result
    signal connected
    signal sended

    run: {
        let mut link = Link::open(&$.radar.port)?;
        $.radar.state = "Radar connected".to_string();
        $.radar.connected();

        while $.radar.wait() {                      // dort jusqu'à un changement ; false si annulé
            let mut command = $.radar.command.lock();
            if command.is_empty() { continue; }     // le continue rend le verrou

            let answer = link.write(&command)?;     // verrou gardé pendant l'échange
            command.clear();
            drop(command);                          // verrou rendu

            $.radar.result = answer;
            $.radar.sended();
        }
        Ok(())
    }

    on_sended: $.root.last = $.radar.result.clone()
    on_error: $.root.connection_error = error.clone()
}
```

Côté interface : `$.radar.start()` (connexion), `$.radar.command = "IDENT".to_string()`, `$.radar.cancel()`
(déconnexion), `$.radar.running` dans les bindings.

### Le nœud

- `run: { … }` s'exécute dans un thread à chaque `start()`. Il renvoie un `ThreadResult`
  (`Result<(), Box<dyn Error + Send + Sync>>`) : `?` accepte n'importe quelle erreur.
- `start()` relance : le run d'avant est annulé et sa fin ignorée (seul le dernier compte). `cancel()` annule.
- `running` (bool) : de `start()` à la fin de `run`, quelle qu'elle soit. Il repasse toujours à `false`,
  aussi après une erreur ou un panic.
- `on_done` : `run` a renvoyé `Ok`. `on_error` : erreur ou panic ; la variable `error` (et la propriété
  `error`) dit pourquoi (`"panic: …"` pour un panic). Sans `on_error`, l'erreur est écrite sur stderr.
- Nœud supprimé (`Loader` fermé), ou moteur détruit : le run est annulé, sa fin ignorée.
- Refusé dans le délégué d'un `Repeater` (erreur de compilation).

### Dans `run`

Le code tourne dans un autre thread : ni `engine` ni les propriétés ordinaires (erreur de compilation
claire pour les deux). Il a :

| Écriture | Effet |
|---|---|
| `$.n.x` | lecture d'une propriété `mutex`, verrou court |
| `$.n.x = v;`, `$.n.x += v;`… | écriture, verrou court ; lire-modifier-écrire sous un seul verrou |
| `let g = $.n.x.lock();` | garde : verrou tenu jusqu'à la fin de `g` (fin du bloc, `?`, `continue`, `drop(g)`, panic) ; `g` se déréférence vers la valeur (`String`, `f32`, `bool`, `Color`), une modification est publiée au relâchement |
| `$.this.wait()` | dort jusqu'à un changement d'une propriété `mutex` (de n'importe quel nœud, par n'importe quel thread) depuis le dernier `wait()`, ou l'annulation ; renvoie `false` si annulé. Aucun changement n'est manqué (compteur de versions) |
| `$.this.wait_timeout(ms)` | pareil, au plus `ms` millisecondes |
| `$.this.cancelled()` | annulé ? |
| `$.n.signal()` | émet le signal ; ses handlers s'exécutent sur le thread de l'interface |

`$.n.signal()` marche aussi hors de `run` (c'est `emit(engine, …)`).

### Les propriétés `mutex`

- `mutex string port`, `mutex number n: 3`… : `number`, `bool`, `string`, `color`, sur n'importe quel nœud.
  La valeur est facultative (celle du type par défaut), comme pour toute propriété typée désormais
  (`string name`).
- Deux copies : celle du moteur (bindings, handlers, dessin) et une valeur partagée (`Arc<Mutex<…>>`)
  pour les threads.
- Écriture d'un thread : dans la valeur partagée, puis postée **avec la valeur écrite** ; au début du
  `process_events` suivant, chaque valeur est recopiée dans le moteur, dans l'ordre, et les bindings et
  `on_x_changed` s'exécutent avant la suivante : trois écritures dans la même frame donnent trois appels de
  `on_x_changed`, chacun avec sa valeur. Un signal est traité à sa place dans cette suite : son handler voit
  les propriétés comme le thread les a laissées en l'émettant (`on_sended` lit la réponse de *son* envoi).
  À la fin, le moteur s'aligne sur la valeur partagée (une écriture de l'interface a pu passer entre deux).
- Écriture de l'interface : dans le moteur tout de suite, et dans la valeur partagée si aucun thread ne
  la tient ; sinon à la frame où elle est libre, après les écritures des threads : écrite après la prise
  du verrou, elle gagne. **L'interface n'attend jamais un verrou.**
- Relire la propriété depuis le thread qui tient sa garde l'attendrait pour toujours : ça panique avec un
  message clair (donc `on_error`).
- Deux threads peuvent se parler par les propriétés `mutex` d'un nœud commun, `wait()` réveillant l'un
  quand l'autre écrit.

### Fonctionnement

- `rml_core` : un `Hub` par moteur (file des posts des threads, version des propriétés `mutex` et
  `Condvar`), une `SharedProp` par propriété `mutex`, un `ThreadJob` par run. `poll_threads()` (appelé par
  `process_events`, utilisable sans fenêtre dans les tests) recopie les écritures, émet les signaux, termine
  les runs, puis réessaie les écritures de l'interface en attente.
- `rml_macros` : `start()` prend les `SharedProp` des propriétés `mutex` que `run` utilise (connues à la
  compilation) et les déplace dans le thread ; `run` est réécrit (`format::transform_thread_tokens`) :
  lectures, écritures, gardes, `wait`, signaux.

### Avec le reste

- **Rust hors de RML** : `engine.shared_prop("node", "prop")` donne la `SharedProp` d'une propriété `mutex` à
  n'importe quel thread Rust (`get`, `set`, `update`, `lock`), ses écritures arrivent comme celles d'un `run`.
  Pas de `wait()` hors d'un ThreadRunner, et `{id}_start`/`{id}_cancel` ne sont appelables que dans le `rml!`
  (depuis Rust : une propriété et son `on_x_changed`).
- **Dans `run`** : du Rust ordinaire, capturé dans un thread : ce qu'il utilise doit être `Send + 'static`
  (pas de `Rc`). Une fonction RML qui utilise le moteur y est refusée avec un message clair ; une fonction
  RML pure ou une fonction Rust s'appellent normalement.
- **Composants** : `mutex` et ThreadRunner marchent dans un fichier de composant (testé), `$.instance.signal()`
  aussi.
- **Modèles** : un modèle ordinaire (`attach_table_model`) reste au moteur. Pour qu'un thread le lise et
  l'écrive, l'attacher partagé : voir « Modèles partagés » ci-dessous.
- **Annulation coopérative** : une lecture bloquante (port série, socket) ne voit `cancel()` qu'à son retour :
  lui donner un délai.
- **async** (btleplug…) : `run` est un thread bloquant ; y créer un petit runtime (`block_on`).

### Modèles partagés

```rust
engine.attach_shared_model("days", Days(Vec::new()));   // le modèle doit être Send
```

Une seule copie des données, derrière un verrou ; l'interface et les threads la modifient avec la même
syntaxe :

```rust
// dans `run`
$.days.add("name", day.label(), "count", n as f32);
let first = $.days.get(0, "count");          // rôle typé par une vue (`model.count: number`)
$.days.set(0, "name", "lundi");
$.days.remove(3);
let n = $.days.row_count();
$.days.replace(Days(rows));                  // toutes les données d'un coup
{
    let mut days = $.days.lock::<Days>();     // le modèle lui-même, sous le verrou
    days.0.retain(|d| d.1 > 0.0);
}                                             // relâché : les vues suivent

// dans l'interface : les mêmes `$.days.add/get/set/remove/notify/row_count`, plus `lock` et `replace`
```

- Chaque opération prend le verrou le temps de l'opération ; `lock()` le garde jusqu'à la fin de sa garde.
- **L'interface attend le verrou** quand un thread le tient (lecture d'une vue, `get` d'un binding ou d'un
  handler) : garder les gardes courtes, jamais pendant une lecture sur le port.
- Les changements faits par un thread sont postés dans la même file que les propriétés et les signaux :
  les vues suivent à la frame suivante, dans l'ordre, et un handler de signal voit toutes les lignes
  ajoutées avant lui.
- Côté interface, `set` ne notifie pas les vues, comme pour tout modèle : `notify(row)` après.
- Les lignes sont désignées par leur indice : si les deux côtés insèrent ou suppriment, l'indice d'un
  délégué peut avoir une frame de retard. Pour agir sur une ligne précise, la retrouver sous une garde
  (par un identifiant de ses données).
- Utiliser la même garde deux fois depuis le même thread panique avec un message clair ; un modèle
  attaché avec `attach_table_model` puis utilisé par un thread est signalé sur stderr.
- Depuis du Rust hors de RML : `engine.shared_model("days")` donne la même poignée (`add`, `get`, `lock`…).

### Limites

- Seuls les `$.n.x` écrits dans `run` sont vus : pas d'accès par nom calculé.
- Une propriété est un état, pas une file : deux commandes posées dans la même frame, la première est
  écrasée. Une file (tableau `mutex` avec `push`/`pop`) reste à faire si le besoin vient.
- Les types RML seulement ; une donnée structurée passe en texte ou par un modèle.
- Un thread par run, sans pool. Pas de wasm (`std::thread`).

## Piste 2 : accélérer le texte (sans threads)

- Un cache de glyphes propre à RML, sans verrou par caractère.
- Les sommets d'un texte gardés dans son nœud tant qu'il ne change pas.
- La liste de dessin reconstruite seulement si la structure, la visibilité, l'opacité ou la découpe changent.

## Piste 3 : bindings en parallèle

À faire seulement pour des dizaines de milliers de bindings, ou des bindings lourds.

- Le macro génère `Fn(&RmlEngine)` quand le code n'écrit rien ; les autres bindings restent en série.
- Dépendances notées par thread ; `RmlEngine: Sync`, donc modèles `Send + Sync`.
- En parallèle seulement au-delà d'un seuil (ordre de grandeur : 1 000).
- À tester : l'ordre change. Les bindings d'une vague lisent tous les valeurs d'avant la vague, ce qui peut demander
  plus de passes.

## Piste 4 : le moteur sur son propre thread

- Il envoie une liste de dessin autonome au thread de la fenêtre, qui lui envoie les événements.
- Il faut d'abord `RmlEngine: Send` et une mesure du texte indépendante de macroquad.
- Peut ajouter une frame de latence.

## Écarté : la mise en page en parallèle

Parents et enfants dépendent les uns des autres, pour moins de 2× à 20 000 nœuds.
