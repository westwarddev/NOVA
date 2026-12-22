# PC-Steuerung, Visual Guidance und Spielsteuerung (NOVA 1.13)

## Was NOVA kann

| Sagst du … | NOVA … | Werkzeug |
| --- | --- | --- |
| „Was sehe ich hier gerade?“ | macht einen Screenshot und erklärt ihn | `look_at_screen` (wie bisher) |
| „Zeig mir, wo ich klicken muss“ | markiert die Stelle mit rotem Kreis, Pfeil und Hinweis und wartet, bis du dort klickst; dann der nächste Schritt | `show_on_screen` |
| „Klick das bitte an“ | klickt selbst, sichtbar, nach deiner Bestätigung | `mouse` (+ `send_input` für Tasten) |
| „Fäll den Baum vor mir“, „Lauf nach vorne“, „Öffne mein Inventar“ | spielt Minecraft mit Tastatur und Maus | `game_control` |

Die Werkzeuge wählt das Sprachmodell selbst anhand dessen, was du sagst. Es gibt keine Module, zwischen denen du wechseln musst.

## In NOVA Live: klicken und schreiben ohne KI

| Sagst du … | NOVA … |
| --- | --- |
| „Klick auf Speichern“, „Doppelklick auf …“, „Rechtsklick auf …“ | klickt das Element mit diesem Namen im vorderen Fenster |
| „Zeig Nummern“, dann „Zwölf“ | setzt auf alles Anklickbare eine Zahl und klickt die genannte an; „Nummern weg“ räumt auf |
| „Tippe Hallo Max“, „Tippe Hallo und drück Enter“ | schreibt ins Feld mit dem Cursor |
| „Diktat“ … „Diktat beenden“ | schreibt alles mit; „Neue Zeile“, „Neuer Absatz“, „Komma“, „Lösch das“, „Enter“ |
| „Kopieren“, „Rückgängig“, „Drück Strg S“ | drückt die Tasten im vorderen Fenster |

- Die Namen und Stellen kommen aus Windows UI Automation (`nova_live/clicks.rs`), nicht aus einem Bild. Programme, die ihre Oberfläche selbst zeichnen (Spiele, Blender), verraten sie nicht; dort hilft weiter die KI mit dem Bildschirmbild.
- Knöpfe, die senden, löschen, kaufen, installieren oder anmelden, klickt dieser Weg nie: Sie gehen an die KI, auch wenn du sie per Nummer wählst.
- In Terminals, Passwortfelder, den Registrierungs-Editor, Windows' Verwaltungskonsolen und Spiele mit Anti-Cheat schreibt und klickt dieser Weg nicht. Ein Befehl für ein Terminal geht an die KI, die wie immer fragt.

## So funktioniert es

- **Koordinaten:** Jeder Screenshot merkt sich, wo er auf dem Bildschirm liegt (`capture::Geometry`, physische Pixel des virtuellen Desktops, auch bei mehreren Monitoren und Skalierung). Das Modell nennt einen Punkt im Bild, NOVA rechnet ihn auf den Bildschirm zurück.
- **Exakte Stellen in normalen Programmen:** Mit `element` + `window` liest NOVA die Position eines Buttons über Windows UI Automation. Das ist genauer als ein Bild. Blender, Unity und Spiele zeichnen ihre Oberfläche selbst; dort gilt nur das Bild.
- **Kontrolle:** Bei `wait: false` bekommt das Modell eine Nahaufnahme mit eingezeichnetem Kreis und kann die Markierung korrigieren, bevor du dich darauf verlässt.
- **Overlay:** Ein eigenes, durchsichtiges Fenster (`guide.html`) liegt über einem Bildschirm, ist immer klick-durchlässig, nimmt nie den Fokus und erscheint auf keinem Screenshot. Markierungen wandern mit, wenn du das Fenster verschiebst, und verschwinden, wenn es minimiert oder geschlossen wird.
- **Maus und Tastatur:** `SendInput`, jede Eingabe mit NOVAs Kennung markiert. Der Zeiger gleitet sichtbar zum Ziel.

## Sicherheit

1. **Nie unbemerkt:** Solange NOVA Maus und Tastatur hat, steht oben „NOVA steuert Maus und Tastatur“. Vor dem Klick sagt NOVA, was sie tut, und zeigt die Stelle.
2. **Sofort zurücknehmen:** Ein Low-Level-Hook beobachtet nur während der Übernahme. Bewegst du selbst die Maus, klickst, scrollst oder drückst eine Taste, hört NOVA sofort auf, lässt alle gehaltenen Tasten los und bricht den Auftrag ab. NOVAs eigene Eingaben erkennt der Hook an ihrer Kennung.
3. **Stopp mit Vorrang:** „Stopp“ im NOVA-Fenster, „NOVA, stopp“ oder Einstellungen → Steuerung → „Jetzt stoppen“ beenden auch ein Werkzeug, das gerade läuft. Zwischen zwei Schritten wird immer geprüft.
4. **Begrenzt:** Mit dem Ende jedes Auftrags gehen Maus, Tastatur, Markierungen und Banner zurück. Spielaufträge haben ein Zeitlimit (Standard 10 Minuten) und höchstens 12 Schritte pro Aufruf; jeder Halte-Schritt dauert höchstens 10 s.
5. **Bestätigung:** Klicks fragen vorher wie alle Änderungen (Manuell und Ausgewogen fragen, Auto nicht). Zeigen fragt nie, es verändert nichts. Spiele steuert NOVA erst, wenn du es in den Einstellungen erlaubt hast.
6. **Terminals (ab 1.13.4):** NOVA tippt in Terminals und Kommandozeilen (Windows Terminal, PowerShell, cmd, Claude Code …) und schickt mit Enter ab (`send_input` mit `submit`). Das gilt als hohes Risiko: Manuell und Ausgewogen fragen mit dem genauen Text, Auto nicht. Hat NOVA im selben Auftrag eine Webseite, eine Datei, ein Fenster oder den Bildschirm gelesen, fragt sie vor dem Tippen in ein Terminal in jedem Modus, auch vom Handy. Windows Terminal hat mehrere Tabs in einem Fenster: Direkt vor dem Tippen und vor Enter prüft NOVA, dass noch derselbe Tab vorne ist (Titel ohne Spinner wie Claude Codes „✳“), sonst hört sie auf. Rechts- und Mittelklick in Terminals bleiben gesperrt (sie fügen die Zwischenablage ein und führen sie aus).
7. **Vom Handy (ab 1.13.4):** Klicken, Tippen und Spiele gehen auch für Aufträge vom Handy, nach dem Modus des Handys. Nur „Zeigen und auf deinen Klick warten“ braucht jemanden am PC.
8. **Nie:** im Registrierungs-Editor und in Windows' Verwaltungskonsolen (`mmc`), in NOVA selbst, in Spielen mit Anti-Cheat (Fortnite, Valorant, CS2 …). NOVA klickt nicht auf Kaufen, Bezahlen, Senden, Löschen oder Installieren, wenn du nicht genau das wolltest.

## Minecraft

- **Nur die Java Edition.** NOVA liest `%APPDATA%\.minecraft\options.txt`:
  - Mausempfindlichkeit, Sichtfeld, invertierte Maus, Raw Input;
  - deine Tastenbelegung (auch umbelegte Tasten).
- **Drehen um einen genauen Winkel:** Minecraft dreht um `Zählimpulse × (0,6·s + 0,2)³ × 8 × 0,15` Grad. Bei 100 % Empfindlichkeit sind 90° genau 600 Impulse.
- **Zielen:** auf einen Punkt im Spielbild über das Sichtfeld.
- **Ablauf eines Auftrags:**
  - Bild ansehen, dann ein paar Schritte, dann ein neues Bild und so weiter. Spielbilder sind kleiner (1024 px) und nur die neuesten 3 bleiben im Gespräch, damit lange Aufträge nicht teuer werden.
  - NOVA hält an und fragt bei Unklarem: Mob, Fallen, wenig Leben, ein unerwartetes Menü.
- **Multiplayer:** NOVA spielt wie eine Person an Maus und Tastatur, ohne Mods und ohne Cheats. Auf fremden Servern fragt sie, ob Automatisierung dort erlaubt ist.
- **Darstellung:** Am besten Fenstermodus oder „Randloses Fenster“. Im exklusiven Vollbild zeigt Windows das NOVA-Banner eventuell nicht an, und „Hey NOVA“ hört im Vollbild nur zu, wenn das in den Spracheinstellungen erlaubt ist. Die eigene Maus oder Tastatur stoppt immer.
- **Andere Spiele:** Die Architektur (`control/`) ist dafür vorbereitet, jedes Spiel braucht aber ein eigenes Profil und eine Prüfung seiner Regeln. Das ist nicht in 1.13.

## Minecraft mit NOVA Bridge und Baritone (ab 1.13.1)

Die Steuerung über Screenshots ist für Aufträge wie „fäll alle Bäume hier“ zu langsam und zu ungenau. Deshalb gibt es die NOVA Bridge.

```
NOVA (agent: minecraft-Werkzeug)
  │  TCP 127.0.0.1, zufälliger Port, zufälliger Schlüssel (config/nova-bridge.json im Spielordner)
  ▼
NOVA Bridge (eigener Fabric-Mod, tools/nova-minecraft-bridge)
  ├─ liest: Position, Leben, Hunger, Inventar, Server, Bäume in den geladenen Chunks
  └─ steuert: Baritone (Open-Source-Bot, LGPL-3.0): mine, goto, follow, farm, stop
```

- **Bäume statt Häuser:** Die Bridge sucht im Umkreis (höchstens 48 Blöcke) alle Stämme (Block-Tag `#minecraft:logs`, also auch Bäume aus Mods) und fasst sie zu Gruppen zusammen. Nur Gruppen, die Blätter berühren, zählen als Baum. Stämme ohne Blätter (verbaut) meldet NOVA als Warnung. Baritone baut nach Holzart und Anzahl ab, nicht nach einzelnen Positionen. Steht ein Haus aus derselben Holzart in der Nähe, kann es deshalb mit erwischt werden; NOVA sagt das vorher.
- **Ein Auftrag:** NOVA holt Minecraft nach vorne, schließt das Pausenmenü und gibt Baritone den Auftrag. Dann schaut sie jede Sekunde nach: Fortschritt (eingesammelte Stämme), Leben, Ende. Nach 4 Minuten meldet sie den Zwischenstand und schaut weiter. Am Ende des NOVA-Auftrags wird Baritone immer gestoppt.
- **Stoppen:** eigene Maus oder Taste, „Stopp“, Leben ≤ 6 oder 8 Punkte verloren, Tod, Zeitlimit.
- **Server:** Bewegen nur im Einzelspieler (auch im LAN geöffnet) und auf Servern, die in Einstellungen → Steuerung erlaubt sind. Lesen geht überall.
- **Automatisch (Standard):** Solange „Spiele steuern“ an ist, prüft NOVA kurz nach dem Start und dann alle 30 Sekunden alle Profile:
  - **Wo:** Modrinth App (Version und Loader aus ihrer `app.db`, nur lesend), Prism/MultiMC (`mmc-pack.json`), CurseForge (`minecraftinstance.json`), jedes Spiel, das NOVA laufen sah (`--gameDir` des Java-Prozesses, Version aus `logs/latest.log`), und eigene Mods-Ordner.
  - **Was:** In jedes Fabric-Profil mit eigener Version kommen die passende Bridge und die passende Baritone-Version.
  - **Aufräumen:** Wechselt ein Profil auf eine Version, die nicht passt, nimmt NOVA die eigene Bridge und das von ihr gelegte Baritone wieder heraus. So startet Minecraft nie wegen NOVA nicht.
  - **Nie angefasst:** ein Baritone, das du selbst installiert hast.
  - **Geteilter Ordner:** `.minecraft` des Minecraft Launchers wird von allen Versionen genutzt und deshalb nur von Hand eingerichtet.
  - **Ohne doppelte Downloads:** Baritone wird einmal von GitHub geladen, gegen eine feste SHA-256-Prüfsumme geprüft und im NOVA-Datenordner zwischengespeichert.
- **Automatisch verbinden:** Jede Bridge trägt sich beim Start in `%USERPROFILE%\.nova\minecraft\<pid>.json` ein (Port, Schlüssel, Version, Spielordner) und beim Beenden wieder aus. NOVA nimmt das neueste laufende Spiel, egal welcher Launcher es gestartet hat. Einträge beendeter Spiele räumt NOVA weg.
- **Andere Clients (Lunar, NoRisk, Feather):**
  - Diese Clients legen ihre Mods an eigenen Orten ab. Unter Einstellungen → Steuerung → „Anderer Client“ wählst du einmal die Version und den Mods-Ordner; danach hält NOVA ihn aktuell.
  - Ob ein Client fremde Fabric-Mods überhaupt lädt, entscheidet der Client. Lunar kann das laut Lunar ab 1.16.5 nur mit Fabric-Mods.
- **Unterstützt:** Fabric, Minecraft 1.20.1 bis 1.21.11. Je Baritone-Release gibt es eine Bridge:
  - 1.20.x läuft mit Java 17, ab 1.20.5 mit Java 21.
  - Neue Versionen: in `tools/nova-minecraft-bridge/build.gradle` und `control/bridge.rs` eintragen, dann `node scripts/build-minecraft-bridge.mjs` (braucht JDK 21).
  - Minecraft 26.x bräuchte Java 25 zum Bauen und ist noch nicht dabei.

## Getestet

- Unit-Tests: Koordinaten-Umrechnung über mehrere Monitore, Overlay-Layout, Erkennen von Nutzereingaben, Minecraft-Einstellungen, Winkel und Zielen, Schritt-Grenzen.
- Echt auf dem Entwicklungs-PC (`cargo test --lib real_input -- --ignored`): NOVAs eigene Tasten- und Mausereignisse werden als NOVAs erkannt; echte Tastendrücke stoppen NOVA.
- Terminal (1.13.4, `cargo test --lib -- --ignored types_into_a_real_terminal`): NOVA tippt in ein eigenes Konsolenfenster (conhost, nie in ein offenes Windows Terminal), drückt Enter, der Befehl läuft und schließt das Fenster.
- Nicht automatisch testbar, also von Hand prüfen: das Overlay-Fenster in der installierten App, ein echter Klick in einer App und Minecraft im Spiel.

## NOVA im Spiel (ab 1.13.2)

- **Anzeige:**
  - Minecraft mit NOVA Bridge: Status in der Actionbar über der Hotbar; Fragen und Antworten im Chat (nur lokal, nie an den Server). Das zeichnet das Spiel selbst, also auch im exklusiven Vollbild.
  - Andere Vollbildspiele: eine kleine Statusanzeige oben rechts im NOVA-Overlay (Fenster- und randloser Modus).
- **Fragen:** NOVA fragt im Spiel, F9 = Ja, F10 = Nein. Die beiden Tasten sind nur reserviert, solange eine Frage offen ist (`control/hud.rs`).
- **Baritone und Maus:**
  - Während Baritone spielt, darf man sich umschauen: Maus, Mausrad, Chat und andere Tasten stoppen nicht.
  - W, A, S, D, Leertaste, Shift, Esc oder ein Klick stoppen sofort.
  - Wenn NOVA selbst Maus und Tastatur führt (Klicken in Apps, Tastensteuerung in Spielen), stoppt weiterhin jede eigene Eingabe.
- **Kein Pausieren:** Solange NOVA mit Minecraft arbeitet, ist „Pausieren bei Fokusverlust“ aus; danach gilt wieder deine eigene Einstellung. NOVA schließt das Pausenmenü selbst und holt Minecraft für Baritone-Aufträge nicht nach vorne.
- **Craften:**
  - Die Bridge legt die Zutaten mit normalen Inventarklicks ins Raster und nimmt das Ergebnis mit Shift-Klick. Welches Item entsteht, entscheidet das Spiel.
  - Wo: 2×2 im Inventar; 3×3 an einer Werkbank in Reichweite, sonst stellt NOVA eine aus dem Inventar hin (über die Nebenhand).
  - Fehlende Bretter und Stöcke stellt NOVA vorher aus Stämmen her.
  - Rezepte kennt NOVA bisher nur für die häufigen Vanilla-Items (Liste in `Crafting.java`).
