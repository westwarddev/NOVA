# NOVA Stream (ab 1.14)

Dein PC-Bildschirm live im Browser deines Handys, mit Maus und Tastatur. Wie ein kleines TeamViewer für dein Heimnetz. Dafür braucht es **keine neue Handy-App**: NOVA liefert die Stream-Seite selbst aus.

## So startest du ihn

1. Im NOVA-Chat auf dem Handy (oder am PC): „Starte den Stream“. NOVA antwortet nur mit einem Link.
2. Antwort lang drücken (kopiert den Link), in Chrome einfügen und öffnen.
3. Einmalig: Chrome-Menü ⋮ → „Zum Startbildschirm hinzufügen“. Danach öffnest du NOVA Stream über das Icon, ohne neuen Link.

Der Link gilt 10 Minuten und genau einmal. Beim Öffnen bekommt dieser Browser einen eigenen Zugang. Ändert sich die Adresse deines PCs im Heimnetz, brauchst du einmal einen neuen Link.

## Bedienen

| Modus | Ein Finger | Zwei Finger |
| --- | --- | --- |
| **Ansehen** | Bild verschieben, doppelt tippen = Nahansicht | Zoomen (nur auf dem Handy, der PC merkt nichts) |
| **Maus** | Tippen = Klick, zweimal tippen = Doppelklick, lange drücken = Rechtsklick, Ziehen = Ziehen mit gedrückter Maustaste | Auseinander/zusammen = Bild zoomen, gemeinsam hoch/runter = Scrollen |
| **Blender** | Ziehen = Ansicht drehen (mittlere Maustaste), tippen = auswählen, lange drücken = Rechtsklick | Auseinander/zusammen = zoomen (Mausrad), gemeinsam ziehen = Ansicht verschieben (Shift + mittlere Maustaste) |

- **Shift, Strg, Alt** bleiben gedrückt, bis du sie wieder antippst. Mit Shift wird Ziehen im Blender-Modus zum Verschieben, mit Strg zum Zoomen.
- **Tastatur:** Text eingeben und „Senden“ (Enter im Feld schickt den Text mit Enter). Dazu Esc, Tab, Enter, ⌫, Entf, Rückgängig, Speichern, Kopieren, Einfügen und im Blender-Modus die Ansichten (Vorne, Rechts, Oben, Kamera, Perspektive, Fokus) und G, R, S, X.
- **Bildschirm:** „Haupt“ und „Bildschirm 2“ wechseln den gezeigten Monitor.
- **Qualität:** Schnell (960 px), Mittel (1280 px), Scharf (1920 px).
- **Vollbild** dreht auf Android ins Querformat, wenn das Handy es erlaubt.

## Sicherheit

- Nur im Heimnetz und nur, solange die Handy-Verbindung (NOVA Companion) am PC an ist. NOVA Stream läuft auf ihrem Port, die Firewall-Regel gilt also schon.
- Zugang nur über den Einmal-Link. Ihn macht NOVA nur auf deinen Wunsch, vom Handy nach dem Freigabe-Modus des Handys (Manuell fragt mit Fingerabdruck, Auto nicht).
- Jedes Bild und jede Eingabe ist verschlüsselt (AES-256-GCM, Schlüssel aus dem Geheimnis des Browsers und frischen Zufallswerten beider Seiten). Niemand sonst im WLAN sieht deinen Bildschirm oder kann klicken, und eine mitgeschnittene Sitzung lässt sich nicht wiederholen.
- Das Geheimnis steht im Link hinter `#`, das schickt der Browser nie mit. Am PC liegt es in der Windows-Anmeldeinformationsverwaltung.
- Immer nur ein Zuschauer. Am PC kommt eine Benachrichtigung, und solange jemand zusieht, steht oben ein Hinweis (der selbst nicht im Stream erscheint).
- Beenden: „Beenden“ auf der Seite, „NOVA, beende den Stream“, oder alle Zugänge löschen mit „NOVA, lösch alle Stream-Zugänge“. Nach 30 Sekunden ohne Lebenszeichen der Seite endet der Stream von selbst.
- Ausgelassen: Fenster mit Administratorrechten nehmen keine Eingaben vom Stream an (Windows sperrt das).

## Grenzen

- Nur im Heimnetz. Unterwegs ginge es später über Tailscale oder ein VPN.
- Kein Ton.
- Ein neues Bild kommt nur, wenn sich am Bildschirm etwas ändert, höchstens 25 pro Sekunde; bei ruhigem Bild schaut NOVA nur fünfmal pro Sekunde nach. Das reicht zum Umsehen in Blender, flüssiges Modellieren ist es nicht.
- Spiele im exklusiven Vollbild bleiben schwarz (Windows gibt ihr Bild so nicht heraus).

## Technik

- `src-tauri/src/stream.rs`: Zugänge (Einmal-Links im Speicher, Browser-Geheimnisse im Credential Manager), Weiche auf dem Companion-Port (`GET /` = Seite, `GET /stream` mit WebSocket = Stream, sonst Companion), Sitzung, Aufnahme-Thread (GDI, JPEG mit `jpeg-encoder`), Eingaben über `control::input::remote_*` und `pc::type_text` / `pc::press_combo`.
- `tools/stream-page/`: die Seite (TypeScript, ohne Framework). `node scripts/build-stream-page.mjs` baut daraus `src-tauri/assets/stream-page.html` (läuft vor `tauri dev` und `tauri build`; die gebaute Datei liegt im Repo).
- Protokoll: Die Seite schickt `{ v, id, nonce }`, NOVA antwortet `{ v, nonce }` oder gar nicht. Danach verschlüsselte Rahmen wie beim Handy (`SecureChannel`), Schlüssel aus `streamKeys` / `stream_keys` (HKDF-SHA256, beide Seiten gegen `fixtures/crypto.json` getestet). Bilder: `0x01`, Länge des Kopfes (u32), Kopf als JSON, JPEG. Die Seite bestätigt jedes Bild; NOVA hat höchstens zwei unbestätigte unterwegs.

## Getestet

- Unit-Tests: Weiche nach Pfad und Upgrade, Link im Fragment, Link nur einmal und nur rechtzeitig, Punkte auf dem gezeigten Bildschirm, JPEG hinter dem Kopf, gleiche Schlüssel in Rust und TypeScript.
- Echt auf dem Entwicklungs-PC im eingebauten Browser (`cargo test --lib --features companion-e2e stream::tests::streams_to_a_real_browser -- --ignored --nocapture`): Link öffnen, Live-Bild beider Bildschirme, Zoom im Ansehen-Modus, Wiederverbinden ohne Link, benutzter Link wird abgelehnt.
- Nicht automatisch geprüft, also auf dem Handy ausprobieren: Gesten am echten Touchscreen, Klicks und Tastatur am PC, Vollbild und Querformat.
