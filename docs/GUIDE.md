# Guide de RML

RML décrit une interface comme QML : un arbre de nœuds, des propriétés, des bindings qui se
recalculent seuls, des handlers. Le macro `rml!` compile cette description en Rust ; le code
des bindings, des handlers et des fonctions est du Rust, avec la syntaxe `$.nœud.propriété`
pour lire et écrire les propriétés.

Ce guide parcourt RML par les exemples du dépôt. **Le code des extraits est recopié des
exemples par `cargo run -p rml_doc`** : il compile et tourne (le lien sous chaque extrait mène
au fichier). Les références :

- [DOLLAR_SYNTAX.md](DOLLAR_SYNTAX.md) : tout ce que permet `$` ;
- [COMPONENTS.md](COMPONENTS.md) : les composants, leurs propriétés, signaux et fonctions (générée) ;
- [EXAMPLES.md](EXAMPLES.md) : les exemples, comment les lancer, ce qu'ils montrent (générée) ;
- [THREADS.md](THREADS.md) : les threads.

## 1. Une première application

<!-- example counter -->
```rust
let mut engine = rml!(
    import "../rml_components"

    Node {
        id: root
        anchors: fill
        color: rgba(242, 242, 242, 255)

        Palette { id: palette }

        number count: 0

        Rectangle {
            id: count_display
            x: 20
            y: 40
            width: 170
            height: 40
            color: rgba(255, 255, 255, 255)
            border_width: 1
            border_color: rgba(200, 200, 200, 255)
            radius: 4
            Text {
                id: count_text
                anchors: center
                font_size: 20
                text: format!("{}", $.root.count as i32)
                color: rgba(30, 30, 30, 255)
            }
        }

        Button {
            id: count_btn
            x: 210
            y: 40
            width: 90
            height: 40
            text: "Count"
            base_color: rgba(70, 130, 180, 255)
            on_click: $.root.count = $.root.count + 1.0
        }
    }
);

let font = load_ttf_font_from_bytes(include_bytes!("../../NotoSans-Regular.ttf")).unwrap();
engine.add_font("noto_sans".to_string(), font);
engine.set_default_font("noto_sans");

loop {
    engine.process_events();
    clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
    rml_core::draw::draw_root(&mut engine);
    next_frame().await
}
```
<sub>[counter.rs:22](../rml_example/src/7tasks/counter.rs#L22)</sub>
<!-- /example -->

- `rml!(…)` construit le moteur (`RmlEngine`) : l'arbre des nœuds, leurs propriétés, leurs
  bindings. Il se lit à la compilation : une propriété inconnue, un nœud mal écrit sont des
  erreurs de compilation.
- `import "../rml_components"` rend disponibles les composants d'un dossier : chaque fichier
  `Nom.rml` est un type, `Nom { … }`. Dans `rml!`, le chemin part du dossier du crate (celui
  de son Cargo.toml) ; dans un fichier `.rml`, du fichier.
- La racine est un nœud ; `anchors: fill` lui fait prendre la fenêtre.
- `Palette { id: palette }` donne le thème aux composants (§9).
- La boucle est celle de macroquad : `process_events` (souris, clavier, callbacks, animations),
  `draw_root` (mise en page et dessin), `next_frame`.

## 2. Nœuds et propriétés

Les types de base : `Node` (un conteneur), `Rectangle`, `Text`, `TextEdit` (du texte saisi,
qu'utilisent TextField et TextArea), `Texture`, `Polyline` (une ligne par des points),
`MouseArea`, `Row` et `Column`, `Repeater`, `Loader`, `Timer`, `ThreadRunner`.

- Chaque type a ses propriétés : `x`, `y`, `width`, `height`, `visible`, `opacity`, `color`,
  `radius`, `border_width`, `text`, `font_size`… On les donne avec `nom: valeur`.
- On en déclare de nouvelles avec leur type : `number count: 0`, `string label: ""`,
  `bool open: false`, `color tint: RED`. Un `number` est un `f32`.
- Le type se donne une fois, à la déclaration, et seulement là. Une propriété du type de nœud
  (`number width: 10`) ou déclarée par le composant (`Button { number radius: 4 }`) prend une
  valeur sans type : sinon, c'est une erreur. Une propriété ni connue ni déclarée sans type
  est aussi une erreur, souvent une faute de frappe (`raduis: 4`).
- `id: nom` nomme un nœud pour `$`. Sans id, le nœud en reçoit un généré.
- Une valeur est une expression Rust : `rgba(242, 242, 242, 255)`, `format!(…)`,
  `if … { … } else { … }`, un bloc `{ … }`.

## 3. Les bindings

Une valeur qui lit `$.n.p` est un **binding** : elle est recalculée quand ce qu'elle lit change.

<!-- example timer-bindings -->
```rust
Text {
    id: elapsed_lbl
    x: 20
    y: 60
    font_size: 15
    color: rgba(60, 60, 60, 255)
    text: format!("Elapsed: {:.1} s / {:.0} s",
            $.root.elapsed,
            $.root.duration)
}

Rectangle {
    id: gauge_track
    x: 20
    y: 90
    width: 400
    height: 24
    color: rgba(220, 220, 220, 255)
    radius: 12
    clip: true

    Rectangle {
        id: gauge_fill
        height: 24
        width: {
            let ratio = $.root.elapsed / $.root.duration.max(0.001);
            ratio.min(1.0) * 400.0
        }
        color: rgba(70, 180, 100, 255)
    }
}
```
<sub>[timer.rs:44](../rml_example/src/7tasks/timer.rs#L44)</sub>
<!-- /example -->

Le texte suit `elapsed` et `duration`, la largeur de la jauge suit leur rapport. Les
dépendances sont relevées à l'exécution : seules les propriétés lues par le dernier calcul
comptent (une branche d'`if` non prise ne crée pas de dépendance).

Affecter une propriété dans un handler (`$.box.width = 50.0;`) **retire son binding**, comme en
QML ; dans un fichier de composant, l'affectation le garde (voir DOLLAR_SYNTAX.md §4).

## 4. Réagir : handlers et signaux

`on_<événement>: code` s'exécute à l'événement. Le code est une instruction ou un bloc.

<!-- example timer-handlers -->
```rust
Slider {
    id: dur_slider
    x: 20
    y: 154
    width: 400
    value: 15
    min: 0
    max: 30
    on_change: $.root.duration = $.dur_slider.value
}

Button {
    id: reset_btn
    anchors: horizontal_center | top
    top_margin: 200
    width: 120
    height: 40
    text: "Reset"
    base_color: rgba(70, 130, 180, 255)
    on_click: $.root.elapsed = 0.0
}
```
<sub>[timer.rs:87](../rml_example/src/7tasks/timer.rs#L87)</sub>
<!-- /example -->

- **Signaux** : `signal change` déclare un signal ; `on_change:` le traite ;
  `emit(engine, "id", "change")` ou `$.n.change()` l'émet.
- **Changement de propriété** : `on_<propriété>_changed:` s'exécute à chaque changement de
  valeur, une fois les bindings recalculés : il voit les propriétés liées déjà à jour (de même
  pour les signaux). Un binding n'est évalué qu'avec des sources à jour, une fois par changement.
- **Événements** : `on_click`, `on_mouse_down`, `on_mouse_up`, `on_mouse_move`,
  `on_mouse_wheel`, `on_mouse_enter`, `on_mouse_leave` (sur une MouseArea), `on_key_down`,
  `on_key_up`, `on_key_pressed`, `on_char_input`, `on_submit`, `on_window_resize`,
  `on_window_focus`, `on_window_lost_focus`, et `on_ready` (une fois, quand
  tout l'arbre existe).

Deux champs qui se mettent à jour l'un l'autre, sans boucle : chacun n'agit que s'il a le focus.

<!-- example temperature-field -->
```rust
TextField {
    id: celsius_input
    width: 130
    height: 36
    placeholder: "Celsius"
    text_color: rgba(30, 30, 30, 255)
    font_size: 15

    on_text_changed: {
        if !$.celsius_input.focused { return; }
        if let Ok(c) = $.celsius_input.text.parse::<f64>() {
            $.fahrenheit_input.text = fmt_temp(add(c * 9.0 / 5.0, 32.0));
        } else {
            $.fahrenheit_input.text = String::new();
        }
    }
}
```
<sub>[temperature.rs:64](../rml_example/src/7tasks/temperature.rs#L64)</sub>
<!-- /example -->

## 5. Fonctions

`fn` déclare une fonction Rust dans l'arbre. Elle reçoit `engine` si elle s'en sert (ou si
elle utilise `$`) ; une fonction pure reste une fonction ordinaire.

<!-- example temperature-fns -->
```rust
fn fmt_a(v: f64) -> String {
    format!("{:.6}", v)
}

fn fmt_temp(v: f64) -> String {
    let s = fmt_a(v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}
```
<sub>[temperature.rs:37](../rml_example/src/7tasks/temperature.rs#L37)</sub>
<!-- /example -->

On l'appelle par son nom (`fmt_temp(v)`), ou par le nœud où elle est écrite (`$.form.send()`).
Une fonction d'un composant s'appelle par l'instance : `$.page_sheet.select(0.0, 0.0)`.

## 6. Le temps : Timer

<!-- example timer-timer -->
```rust
Timer {
    id: tick
    running: $.root.elapsed < $.root.duration
    on_tick: {
        let dt = $.tick.frame_time;
        $.root.elapsed = ($.root.elapsed + dt).min($.root.duration);
    }
}
```
<sub>[timer.rs:111](../rml_example/src/7tasks/timer.rs#L111)</sub>
<!-- /example -->

`on_tick` s'exécute à chaque frame tant que `running` est vrai ; `frame_time` est la durée de
la frame. Ici `running` est un binding : le timer s'arrête seul à la fin.

## 7. Mise en page

- **Ancres** : `anchors: fill`, `center`, `horizontal_center | top`, `left | right`… avec
  `margins`, `top_margin`, `left_margin`… Une ancre place le nœud dans son parent.
- **Row et Column** : leurs enfants côte à côte ou l'un sous l'autre, `spacing` entre eux.
  `stretch: 1` donne à un enfant la place qui reste (partagée selon les `stretch`).
  Une Row prend la hauteur de ses enfants, ou celle qu'on lui donne (`height`) : ils y sont
  centrés, ou placés par leurs ancres. De même pour la largeur d'une Column.
- `elide: right` coupe un texte trop long par « … ».

<!-- example times-header -->
```qml
Row {
    anchors: left | right
    spacing: 12

    Button { id: page_back_btn  width: 40  height: 32  icon: "go-previous"  on_click: $.page.close() }
    Text { stretch: 1  elide: right  font_size: $.palette.font_size_lg  color: $.palette.text  text: $.page.title }
    Button {
        id: page_chart_btn
        height: 32
        text: tr("Graphique")
        on_click: {
            $.page_sheet.commit();
            engine.set_focused_node("");
            emit(engine, $.page.id, "open_chart");
        }
    }
    Button {
        id: page_summary_btn
        height: 32
        text: tr("Récapitulatif")
        on_click: {
            $.page_sheet.commit();
            engine.set_focused_node("");
            emit(engine, $.page.id, "open_summary");
        }
    }
    ComboBox { id: page_files  width: 240  model_name: "time_files"  on_change: $.page.show(report_file("times", &$.page_files.selected)) }
}
```
<sub>[Times.rml:90](../rml_example/timetracker/screens/Times.rml#L90)</sub>
<!-- /example -->

Le titre prend la place entre le bouton retour et les boutons de droite, et se coupe si la
fenêtre est étroite.

## 8. Composants

### Utiliser un composant

Les composants fournis sont décrits dans [COMPONENTS.md](COMPONENTS.md) : Button, TextField,
TextArea, CheckBox, ComboBox, Slider, ListView, TableView, Sheet, Popup, Card, Graph,
Settings… On leur donne leurs propriétés, on traite leurs signaux, on appelle leurs fonctions.
Leurs enfants vont où le composant les met (le contenu d'une Card, le délégué d'une ListView).

### Écrire un composant

Un composant est un fichier `.rml` : un nœud racine, dont le type est le type de base. Les ids
du fichier commencent par l'id de la racine (`root_card`, `root_card_title`…) : chaque
instance les renomme (`b1`, `b1_title`), ce qui permet plusieurs instances.

<!-- example card -->
```qml
// A box to put things in: a background, a border and a shadow.
Rectangle {
    id: root_card
    width: 200
    height: 150
    color: $.palette_color("surface", Color::from_rgba(255, 255, 255, 255))
    radius: $.palette_number("radius_md", 8.0)
    border_width: 1
    border_color: $.palette_color("border", Color::from_rgba(209, 211, 220, 255))
    shadow_blur: 5
    shadow_spread: -2
    shadow_y: 5
}
```
<sub>[Card.rml:2](../rml_components/Card.rml#L2)</sub>
<!-- /example -->

Ses propriétés, signaux et fonctions sont ceux déclarés sur la racine. Le début de Slider :

<!-- example slider-head -->
```qml
Rectangle {
    id: root_slider
    width: 200
    height: $.root_slider.thumb + 6.0
    color: Color::from_rgba(0, 0, 0, 0)
    // The side of the thumb, the height of the track.
    number thumb: $.palette_number("slider_thumb", 18.0)
    number track: $.palette_number("slider_track", 6.0)

    number value: 0
    number min: 0
    number max: 1
    bool dragging: false
    signal change

    // With the keyboard: Tab (or a click), then the arrows move by `key_step` (0: a twentieth
    // of the range), Page Up / Down by five times as much, Home and End go to the ends.
    number key_step: 0
    tab_stop: true
    bool focused: false

    fn focus() {
        engine.set_focused_node($.root_slider.id);
    }
```
<sub>[Slider.rml:6](../rml_components/Slider.rml#L6)</sub>
<!-- /example -->

Le commentaire au-dessus de la racine et de chaque déclaration devient sa documentation dans
COMPONENTS.md.

### Un écran est un composant

Le suivi du temps (`rml_example/timetracker`) a ses écrans dans `screens/`, importés comme des
composants :

<!-- example tt-imports -->
```rust
import "../../rml_components"
import "screens"
```
<sub>[main.rs:49](../rml_example/timetracker/src/main.rs#L49)</sub>
<!-- /example -->

Un écran déclare ce qu'il montre et ce qu'il annonce :

<!-- example times-screen -->
```qml
// The files of the times of a report, in a sheet (the model `times`): each change is written
// in the file.
Node {
    id: page
    anchors: fill

    string title: ""
    // The file shown, the titles of its columns (separated by tabs) and its total.
    string file: ""
    string columns: ""
    string total: ""
    signal close
    // The chart of the times of the report.
    signal open_chart
    // The time spent by project, for the invoices.
    signal open_summary
```
<sub>[Times.rml:4](../rml_example/timetracker/screens/Times.rml#L4)</sub>
<!-- /example -->

et l'annonce avec `emit` :

<!-- example times-close -->
```qml
fn close() {
    $.page_sheet.cancel();
    engine.set_focused_node("");
    emit(engine, $.page.id, "close");
}
```
<sub>[Times.rml:51](../rml_example/timetracker/screens/Times.rml#L51)</sub>
<!-- /example -->

Depuis l'extérieur, les nœuds d'une instance se lisent par chemin : `$.b1.icon.tint`, et tout
est accessible (rien n'est privé ; le `_` d'une propriété n'est qu'une convention).

## 9. Le thème : Palette

`Palette { id: palette }` porte les couleurs, les tailles des textes et des contrôles, les
rayons des coins. Elle commence avec l'apparence du bureau (couleurs, police, taille du texte,
y compris le schéma de KDE).

- `$.palette.text`, `$.palette.font_size_lg` : ses propriétés, dans des bindings ;
- `$.palette_color("accent", BLUE)` : la même chose avec une valeur par défaut (pour un
  composant qui peut servir sans Palette) ;
- `$.palette.preset("dracula")`, `$.palette.preset_system()` : changer de thème ; tout ce qui
  lit la palette suit.

## 10. Modèles et listes

Les données d'une liste viennent d'un **modèle de table**, écrit en Rust : un type qui
implémente `RmlTableModel`, ses lignes ayant des rôles nommés.

<!-- example crud-model -->
```rust
/// The people: (name, surname). The list shows them through a ProxyModel, filtered.
struct CrudModel {
    entries: Vec<(String, String)>,
}

impl RmlTableModel for CrudModel {
    fn row_count(&self) -> usize { self.entries.len() }
    fn col_count(&self) -> usize { 1 }
    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        let (name, surname) = &self.entries[row];
        match role {
            "name"    => AbstractValue::String(name.clone()),
            "surname" => AbstractValue::String(surname.clone()),
            _         => AbstractValue::Null,
        }
    }
    fn set_data(&mut self, row: usize, _col: usize, role: &str, value: AbstractValue) -> bool {
        let (name, surname) = &mut self.entries[row];
        match role {
            "name"    => *name = value.to_string(),
            "surname" => *surname = value.to_string(),
            _         => return false,
        }
        true
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let role = |name: &str| roles.iter().find(|(r, _)| *r == name).map_or(String::new(), |(_, v)| v.to_string());
        self.entries.insert(at, (role("name"), role("surname")));
        true
    }
    fn remove_row(&mut self, row: usize) -> bool {
        self.entries.remove(row);
        true
    }
}
```
<sub>[crud.rs:20](../rml_example/src/7tasks/crud.rs#L20)</sub>
<!-- /example -->

On l'attache au moteur sous un nom :

<!-- example crud-attach -->
```rust
let people = [("Emil", "Hans"), ("Mustermann", "Max"), ("Tisch", "Roman")];
let entries = people.iter().map(|(name, surname)| (name.to_string(), surname.to_string())).collect();
engine.attach_table_model("crud_model", Box::new(CrudModel { entries }));
```
<sub>[crud.rs:273](../rml_example/src/7tasks/crud.rs#L273)</sub>
<!-- /example -->

### Repeater

Un `Repeater` crée son enfant (le délégué) pour chaque ligne. Les rôles sont déclarés
(`model.name: string`) et lus par `$.repeater.model.role` ; l'item connaît sa ligne par
`$.item.row` (`$.item.index` est le numéro de l'item, qui ne suit pas les lignes insérées ou
supprimées avant lui).

<!-- example crud-repeater -->
```rust
Repeater {
    id: crud_list
    model: crud_view
    model.name: string
    model.surname: string

    Rectangle {
        id: crud_row
        height: 32
        width: 500
        color: if $.crud_view.source_row($.crud_row.row) == $.root.selected {
            rgba(210, 225, 245, 255)
        } else {
            rgba(255, 255, 255, 255)
        }
        border_width: 0

        Text {
            id: crud_row_text
            x: 10
            anchors: vertical_center
            font_size: 15
            text: format!("{}, {}", $.crud_list.model.surname, $.crud_list.model.name)
            color: rgba(30, 30, 30, 255)
        }

        Rectangle {
            id: crud_row_sep
            x: 0
            y: 31
            width: 500
            height: 1
            color: rgba(220, 220, 220, 255)
        }

        MouseArea {
            id: crud_row_ma
            anchors: fill
            on_click: {
                // The row of the source: the list may change, filtered again.
                $.root.selected = $.crud_view.source_row($.crud_row.row);
                $.name_input.text = $.crud_list.model.name.clone();
                $.surname_input.text = $.crud_list.model.surname.clone();
            }
        }
    }
}
```
<sub>[crud.rs:168](../rml_example/src/7tasks/crud.rs#L168)</sub>
<!-- /example -->

Dans le délégué, `$.crud_row…` désigne l'item de la ligne où le code s'exécute. Hors du
délégué, c'est une erreur de compilation : lire une ligne par le modèle
(`$.crud_model.get(i, "name")`) ou un item par sa place (`$.crud_list.childrens[i].…`).

### ProxyModel : filtrer et trier sans copier

Un `ProxyModel` montre les lignes d'un autre modèle (sa `source`), celles que `filter` accepte,
dans l'ordre de `sort`. Il ne copie rien : ses lignes renvoient à celles de la source. Les vues
le prennent comme n'importe quel modèle (`model: crud_view`).

<!-- example crud-proxy -->
```rust
ProxyModel {
    id: crud_view
    source: crud_model
    model.surname: string
    filter: $.crud_view.model.surname.to_lowercase().starts_with(&$.prefix_input.text.to_lowercase())
    sort: $.crud_view.model.surname.to_lowercase()
}
```
<sub>[crud.rs:74](../rml_example/src/7tasks/crud.rs#L74)</sub>
<!-- /example -->

- `filter` (un booléen) et `sort` (une clé) lisent la ligne testée par `$.vue.model.role`, les
  rôles déclarés sur le ProxyModel avec leur type. Ailleurs, `$.vue.model.role` est une erreur
  de compilation : on lit ses lignes par `$.vue.get(i, "role")`.
- Ce sont des bindings : quand ce qu'ils lisent change (`$.prefix_input.text`), le proxy teste
  toutes les lignes à nouveau, et ses vues ne reçoivent que les lignes qui partent et celles
  qui arrivent.
- Quand la source change, seules les lignes touchées sont testées : une ligne modifiée reste
  à sa place, entre, sort, ou se déplace si sa clé a changé.
- La clé de `sort` : un nombre, un texte, un booléen, un tuple de clés,
  `std::cmp::Reverse(…)` pour une partie dans l'autre sens. `sort_descending: true` inverse
  l'ordre ; à clés égales, l'ordre de la source.
- `$.vue.count` : le nombre de ses lignes.
- Ce qui est fait au proxy est fait à la source : `$.vue.set(i, …)`, `notify(i)`, `remove(i)`
  agissent sur la ligne de la source que montre la ligne `i` ; `add(…)` ajoute à la source
  (la ligne apparaît si le filtre l'accepte). `$.vue.source_row(i)` donne cette ligne de la
  source, -1 pour aucune : de quoi garder une sélection quand le filtre change.

<!-- example crud-actions -->
```rust
// Added to the source: shown if the filter accepts it.
on_click: if !$.surname_input.text.is_empty() {
        $.crud_view.add("name", $.name_input.text.clone(), "surname", $.surname_input.text.clone());
    }
```
<sub>[crud.rs:232](../rml_example/src/7tasks/crud.rs#L232)</sub>
<!-- /example -->

Un proxy peut avoir un autre proxy pour source. En Rust, `engine.attach_proxy_model("vue",
"source", regle)` avec un type qui implémente `RmlProxy` (`accepts`, `compare`), et
`engine.proxy_invalidate("vue")` quand ce qu'il décide change.

### ListView

Pour une longue liste, une `ListView` ne crée des délégués que pour les lignes visibles et les
réutilise en défilant. Le délégué lit sa ligne par `$.its_id.row`.

<!-- example tracker-list -->
```qml
ListView {
    id: page_list
    anchors: fill
    margins: 4 // inside the rounded corners
    top_margin: 34 // under the titles
    model: page_tasks
    model.activity: string
    model.category: string
    model.tag: string
    model.usage: string
    item_height: 36
    tab_stop: true
    // A row of the list, a row of `tasks`. Only when the user moved: not when the
    // list follows the task chosen (it shows it already).
    on_current_changed: {
        let row = $.page_list.current;
        if row >= 0.0 && row != $.page_tasks.row_of($.session.selected) {
            $.page.select($.page_tasks.source_row(row));
        }
    }
    pool_size: ($.page_frame.computed_height / 36.0).ceil() + 2.0

    Rectangle {
        id: page_item
        width: $.page_list.computed_width
        height: 36
        color: if $.session.selected >= 0.0 && $.session.selected == $.page_tasks.source_row($.page_item.row) {
                let c = $.palette.accent; Color::new(c.r, c.g, c.b, 0.2)
            }
            else { Color::from_rgba(0, 0, 0, 0) }

        MouseArea { anchors: fill  on_click: $.page_list.choose($.page_item.row) }

        // The columns share what the button leaves.
        Row {
            anchors: fill
            left_margin: 12
            right_margin: 32 // the scroll bar, as in the titles
            spacing: 8

            Text { stretch: 1  elide: right  font_size: $.palette.font_size_md  color: $.palette.text  text: $.page_list.model.activity }
            Text { stretch: 1  elide: right  font_size: $.palette.font_size_md  color: $.palette.text  text: $.page_list.model.category }
            Text { stretch: 1  elide: right  font_size: $.palette.font_size_md  color: $.palette.text  text: $.page_list.model.tag }
            Text { width: 110  align: right  elide: left  font_size: $.palette.font_size_sm  color: $.palette.text_muted  text: $.page_list.model.usage }
            // Tab stops at the button of the current row only; deleting is in
            // the popup.
            Button {
                id: page_item_edit
                tab_stop: $.page_list.current == $.page_item.row
                width: 30
                height: 26
                icon: "document-edit"
                on_click: $.page.edit_task($.page_tasks.source_row($.page_item.row))
            }
        }
    }
}
```
<sub>[Tracker.rml:396](../rml_example/timetracker/screens/Tracker.rml#L396)</sub>
<!-- /example -->

### Modifier un modèle depuis RML

`$.tasks.add("role", v, …)`, `$.tasks.set(row, "role", v)` puis `$.tasks.notify(row)`,
`$.tasks.remove(row)`, `$.tasks.row_count()`, `$.tasks.get(row, "role")` : voir
DOLLAR_SYNTAX.md §6. Le modèle doit accepter l'ajout et la suppression (`insert_row`,
`remove_row` de `RmlTableModel`).

## 11. Plusieurs écrans : Loader

Un `Loader` crée son enfant quand `active` devient vrai et le supprime quand il redevient
faux : un écran n'existe que pendant qu'il est montré.

<!-- example tt-loader -->
```rust
Loader {
    id: times_loader
    anchors: fill
    active: $.root.screen == "times"
    on_loaded: $.times_page.open($.root.report, $.root.times_file)

    Times {
        id: times_page
        on_close: $.root.screen = $.root.back
        on_open_chart: $.root.screen = "chart"
        on_open_summary: $.root.screen = "summary"
    }
}
```
<sub>[main.rs:184](../rml_example/timetracker/src/main.rs#L184)</sub>
<!-- /example -->

`on_loaded` s'exécute quand l'enfant vient d'être créé : ici, on lui dit quel rapport ouvrir.
Ce qui doit survivre aux écrans vit au-dessus d'eux (dans la racine).

## 12. Animations

`animate propriété: durée [courbe]` : une nouvelle valeur est atteinte en `durée` ms, qu'elle
vienne d'un binding ou d'une affectation.

<!-- example animate -->
```rust
Button {
    anchors: left
    text: if $.panel.open { "Close" } else { "Open" }
    on_click: $.panel.open = !$.panel.open
}

Rectangle {
    id: panel
    anchors: left
    bool open: false
    width: if $.panel.open { 230.0 } else { 60.0 }
    animate width: 400
    height: 160
    radius: 8
    color: if $.panel.open { $.palette.accent } else { $.palette.success }
    animate color: 400 linear
}
```
<sub>[animations.rs:80](../rml_example/src/animations.rs#L80)</sub>
<!-- /example -->

`engine.set_animations_enabled(false)` les coupe toutes.

## 13. Threads

Un `ThreadRunner` exécute son bloc `run` dans un thread. Le thread ne voit pas le moteur : il
lit et écrit les propriétés **`mutex`**, que l'interface recopie à chaque frame.

<!-- example thread-primes -->
```rust
ThreadRunner {
    id: primes
    mutex number progress
    mutex number found
    on_done: $.simple.status = format!("{} primes below 10 000 000.", $.primes.found)
    on_error: $.simple.status = format!("Stopped: {error}.")

    run: {
        let limit = 10_000_000u32;
        let mut found = 0;
        for n in 2..limit {
            if $.primes.cancelled() {
                return Err("cancelled".into());
            }
            if (2..).take_while(|d| d * d <= n).all(|d| n % d != 0) {
                found += 1;
            }
            if n % 50_000 == 0 {
                $.primes.progress = n as f32 / limit as f32;
                $.primes.found = found as f32;

            }
        }
        $.primes.progress = 1.0;
        $.primes.found = found as f32;
        Ok(())
    }
}
```
<sub>[threads_example.rs:121](../rml_example/src/threads_example.rs#L121)</sub>
<!-- /example -->

Deux threads peuvent se parler par les propriétés `mutex` d'un nœud commun :

<!-- example thread-bus -->
```rust
Node {
    id: bus
    mutex string turn: "alice"
    mutex number ball
    mutex string said
    on_said_changed: {
        let mut lines: Vec<String> = $.talk.log.lines().map(str::to_string).collect();
        lines.push($.bus.said.clone());
        let start = lines.len().saturating_sub(8);
        $.talk.log = lines[start..].join("\n");
    }
}
```
<sub>[threads_example.rs:175](../rml_example/src/threads_example.rs#L175)</sub>
<!-- /example -->

<!-- example thread-alice -->
```rust
ThreadRunner {
    id: alice
    run: {
        loop {
            while $.bus.turn != "alice" {
                if !$.alice.wait() { return Ok(()); }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            if $.alice.cancelled() { return Ok(()); }
            $.bus.ball += 1.0;
            $.bus.said = format!("Alice: ping {}", $.bus.ball);
            $.bus.turn = "bob".to_string();
        }
    }
}
```
<sub>[threads_example.rs:235](../rml_example/src/threads_example.rs#L235)</sub>
<!-- /example -->

`$.alice.wait()` dort jusqu'au prochain changement d'une propriété `mutex`. Un modèle peut
aussi être partagé, écrit par le thread et par l'interface :

<!-- example shared-sampler -->
```rust
ThreadRunner {
    id: sampler
    run: {
        let mut seed = 12345u32;
        for n in 1.. {
            std::thread::sleep(std::time::Duration::from_millis(400));
            if $.sampler.cancelled() {
                return Ok(());
            }
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let value = (seed >> 16) % 100;
            $.samples.add("name", format!("Sample {n}: {value}"), "value", value as f32);
            if $.samples.row_count() > 30 {
                $.samples.remove(0);
            }
        }
        Ok(())
    }
}
```
<sub>[threads_example.rs:344](../rml_example/src/threads_example.rs#L344)</sub>
<!-- /example -->

<!-- example shared-attach -->
```rust
engine.attach_shared_model("samples", Samples(Vec::new()));
```
<sub>[threads_example.rs:369](../rml_example/src/threads_example.rs#L369)</sub>
<!-- /example -->

Tout le détail : [THREADS.md](THREADS.md).

## 14. Traduction

Les textes passent par `tr` ; leurs paramètres sont nommés :

<!-- example times-tr -->
```qml
$.page.title = tr("Temps : {report}", report: $.reports.get(row, "name"));
```
<sub>[Times.rml:34](../rml_example/timetracker/screens/Times.rml#L34)</sub>
<!-- /example -->

Les traductions sont des fichiers TOML par langue (`lang/en.toml`), chargés au démarrage :

<!-- example tt-languages -->
```rust
for (language, texts) in [
    ("en", include_str!("../../../rml_components/lang/en.toml")),
    ("en", include_str!("../lang/en.toml")),
    ("fr", include_str!("../lang/fr.toml")),
] {
    engine.add_language(language, texts).unwrap();
}
let saved = engine.get_string_property_of_node("settings", "language", String::new());
engine.set_language(language(&saved));
```
<sub>[main.rs:238](../rml_example/timetracker/src/main.rs#L238)</sub>
<!-- /example -->

`cargo run -p rml_tr -- rml_example/timetracker` ajoute aux fichiers de langue les textes qui
leur manquent (vides, à traduire) et signale ceux qui ne servent plus ; `--check` échoue s'il
reste quelque chose à faire. `engine.set_language("en")` change de langue : tous les `tr` se
recalculent.

## 15. Tester sans fenêtre

Le moteur tourne sans fenêtre : un test construit l'arbre, émet des signaux, fait tourner les
callbacks et lit les propriétés.

<!-- example test-engine -->
```rust
/// `$.n.x = 5` takes the numbers of Rust (integers too), a `string` property text of any
/// kind; `$.form.send()` calls the fn written in `form`.
#[test]
fn assigned_values_of_any_number_type_and_text() {
    let mut engine = rml!(
        Node {
            id: root
            number n: 0
            number m: 0
            string s: ""
            signal go
            on_go: {
                let count: usize = 3;
                let name = String::from("ab");
                $.root.n = 5;
                $.root.n += count;
                $.root.m = &count;
                $.root.s = "x";
                $.root.s += 'y';
                $.root.s += &name;
                $.form.send();
            }
            Node { id: form  number sent: 0  fn send() { $.form.sent += 1; } }
        }
    );
    engine.run_callbacks();
    emit(&mut engine, "root", "go");
    engine.run_callbacks();
    assert_eq!(engine.get_number_property_of_node("root", "n", -1.0), 8.0);
    assert_eq!(engine.get_number_property_of_node("root", "m", -1.0), 3.0);
    assert_eq!(engine.get_string_property_of_node("root", "s", String::new()), "xyab");
    assert_eq!(engine.get_number_property_of_node("form", "sent", -1.0), 1.0);
}
```
<sub>[regression_tests.rs:2675](../rml_example/tests/regression_tests.rs#L2675)</sub>
<!-- /example -->

- `emit(&mut engine, "id", "signal")` simule un signal (un clic de bouton émet `click`) ;
- `engine.run_callbacks()` exécute ce qui est en attente (handlers, bindings) ;
- `engine.get_number_property_of_node("id", "prop", défaut)` (et `string`, `bool`, `color`)
  lit le résultat.

Les erreurs de compilation attendues se testent avec trybuild
(`rml_example/tests/compile_errors/`), les parcours complets d'une application avec les
scénarios de `rml_drive` ([SCENARIOS.md](SCENARIOS.md)).

## Mettre à jour cette documentation

`cargo run -p rml_doc` régénère COMPONENTS.md, EXAMPLES.md et les extraits de ce guide ;
`cargo test` échoue si l'un d'eux n'est plus à jour. Pour ajouter un extrait : entourer les
lignes d'un exemple de `// doc:begin nom` et `// doc:end nom` (une ligne finissant par
`// doc:hide` est omise), puis écrire ici `<!-- example nom -->` suivi de
`<!-- /example -->`.
