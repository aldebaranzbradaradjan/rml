# Threads dans RML : état des lieux et pistes

Notes du 2026-12-17, pour un futur travail. **Rien n'est implémenté** : le sujet est mis de côté.
Code lu : commit `a89db0b`, plus les modifications non commitées de ce jour-là.

## En bref

- Tout le moteur tourne sur un seul thread.
- Pour une UI classique, le paralléliser rapporte peu : le premier coût CPU est le texte.
- Le plus utile serait de ne jamais bloquer l'UI (travail en arrière-plan), puis d'accélérer le texte.
- Une app peut déjà threader son travail avec un canal (voir plus bas), avec des limites.

## État actuel

- **Frame**, en série : `process_events` (événements, callbacks et bindings, animations, timers) → `draw_root`
  (mise en page, liste de dessin, dessin) → `next_frame`. Un handler ou un `data()` de modèle lent fige la fenêtre.
- **Aucune entrée depuis un autre thread** : ni canal, ni `post`.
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

## Piste 1 : un nœud `ThreadRunner`

Un type intégré, comme `Timer` : un composant `.rml` ne suffit pas, le macro doit générer le passage entre threads.
Syntaxe proposée, pas encore validée :

```rust
ThreadRunner {
    id: import_job
    // Thread UI, à chaque start()
    input: ($.root.path.clone(), $.root.year)
    // Autre thread : ni `$` ni `engine` ; `input` et `job` fournis
    run: {
        let (path, year) = input;
        let rows = import(&path, year, |p| job.progress(p), || job.cancelled())?;
        Ok(rows)
    }
    // Thread UI : `result` ou `error` fournis
    on_done: engine.attach_table_model("rows", Box::new(Rows(result)))
    on_error: $.root.message = error
}
```

- Méthodes `start()` et `cancel()` ; propriétés `running` et `progress`, lisibles par les bindings.
- `input` et `result` : n'importe quel type `Send`, sans passer par `AbstractValue`.
- `$` dans `run` : erreur de compilation qui renvoie vers `input`.
- Une erreur ou un panic va dans `on_error` ; `running` repasse toujours à `false`.
- Annulation coopérative. `start()` pendant un travail annule l'ancien : seul le dernier résultat compte.
- Nœud supprimé (`Loader` fermé) : travail annulé, résultat ignoré.

À faire :
1. `rml_core` : `engine.spawn(…)`, et une file de résultats vidée au début de `process_events`. Les modèles n'ont pas
   besoin d'être `Send`.
2. `rml_types` : le type et ses propriétés.
3. `rml_macros` : `input`, `run`, `on_done`, `on_error`, les méthodes, l'interdiction du `$`.
4. Tests : résultat, erreur, panic, annulation, relance, nœud supprimé.

Pour une v1 : un thread par travail, sans pool, et refus dans un `Repeater`. Ensuite : `auto: true` (relancer quand
`input` change). À part : wasm, où `std::thread` ne marche pas.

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
