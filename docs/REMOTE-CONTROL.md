# Fernsteuerung und Discord-Abschlussrunde (NOVA 1.12.2)

## Fernsteuerung: So hängt alles zusammen

```
Handy (NOVA Companion)
  │  im Heimnetz: verschlüsselte WebSocket-Verbindung (wie bisher, Port 47621)
  │  unterwegs:   HTTPS zum eigenen NOVA-Relay (VPS), versiegelte Boxen
  ▼
NOVA-Relay (server/relay)  ── Postfach je Relay-Schlüssel, liest und fälscht nichts
  ▲                     ▲
  │ HTTPS, nur ausgehend │ HTTPS, nur ausgehend
NOVA am PC              Weck-Helfer (tools/nova-wake) auf einem Gerät, das zu Hause immer an ist
                          └─► Magic Packet (UDP-Broadcast) ─► Netzwerkkarte des ausgeschalteten PCs
```

- **Herunterfahren / Neu starten / Status / Abbrechen**: Das Handy schickt `power.command`. Im Heimnetz über die bestehende Verbindung, unterwegs als versiegelte Box über das Relay. NOVA prüft Fingerabdruck-Nachweis, Alter (höchstens 2 Minuten) und ob die Befehls-ID schon einmal kam (dauerhaft gespeichert, 10 Minuten), und ruft dann Windows' `shutdown.exe /s|/r /t <Vorwarnzeit>` auf. Erst wenn Windows das annimmt, meldet NOVA Erfolg.
- **Starten (Wake-on-LAN)**: Ein ausgeschalteter PC kann nichts empfangen außer einem Magic Packet im eigenen Netz. Im Heimnetz schickt das Handy es selbst. Unterwegs schickt es der Weck-Helfer, den das Handy über das Relay beauftragt. Ob der PC wirklich hochgefahren ist, erkennt das Handy daran, dass NOVA sich wieder meldet (bis zu 3 Minuten).
- **Kein offener Port**: Weder am Router noch am PC muss etwas von außen erreichbar sein. PC und Weck-Helfer bauen nur ausgehende HTTPS-Verbindungen zum Relay auf.

### Sicherheit

| Was | Wie |
| --- | --- |
| Verschlüsselung | Ende-zu-Ende: X25519 (Schlüssel der Kopplung) → HKDF-SHA256 → AES-256-GCM, zufällige Nonce, Gerät und Richtung im AAD. Das Relay sieht nur Boxen. Transport zusätzlich per HTTPS. |
| Authentifizierung | Handy beim Relay: Token aus derselben Schlüsselableitung, das Relay speichert nur SHA-256. PC beim Relay: sein Relay-Schlüssel. Weck-Helfer: eigener Schlüssel, NOVA speichert nur den Hash. |
| Befehle nur von gekoppelten Handys | Eine Box öffnet sich nur mit den Schlüsseln eines gekoppelten Handys. Entkoppeln sperrt dessen Token sofort. |
| Fingerabdruck | Herunterfahren/Neustart brauchen standardmäßig ein HMAC mit dem biometrisch gesperrten Freigabe-Schlüssel des Handys. |
| Mehrfache/ungewollte Befehle | Befehls-ID nur einmal (auch über Neustarts), höchstens 2 Minuten alt, das Relay verwirft Befehle an den PC nach 30 Sekunden, ein Befehl gleichzeitig in der App, Bestätigungsdialog, Vorwarnzeit am PC (abbrechbar). |
| Klartext-Geheimnisse | Keine: Relay-Schlüssel und PC-Schlüssel in der Windows-Anmeldeinformationsverwaltung, auf dem Handy im Android Keystore, auf dem Relay nur Hashes. |

## Einrichtung

### 1. NOVA am PC
1. Plugin „NOVA Companion“ installiert und ein Handy gekoppelt (wie bisher).
2. Einstellungen → **Fernsteuerung** → einschalten. „Mit Fingerabdruck bestätigen“ an lassen.
3. Für unterwegs: NOVA-Relay im Discord-Tab eingerichtet (Adresse + Schlüssel). Das Relay muss die Version mit `/v1/remote/*` haben (siehe unten).
4. „Bereit für Wake-on-LAN?“ → **Prüfen** und rote Punkte beheben.

### 2. Windows (Windows 10 und 11)
- Geräte-Manager → Netzwerkadapter (LAN) → Eigenschaften:
  - **Erweitert**: „Wake on Magic Packet“ / „Bei Magic Packet aufwecken“ = Aktiviert; bei Realtek zusätzlich „Wake-On-Lan herunterfahren“ (S5WakeOnLan) = Aktiviert; „WoL / Link-Geschwindigkeit reduzieren“ darf an bleiben.
  - **Energieverwaltung**: „Gerät kann den Computer aus dem Ruhezustand aktivieren“ an, „Nur Magic Packet …“ an.
- Systemsteuerung → Energieoptionen → „Auswahl der Netzschaltereinstellungen“ → **Schnellstart aktivieren aus**. (NOVA selbst fährt immer vollständig herunter; das Startmenü nutzt sonst den Schnellstart, aus dem viele Karten nicht aufwachen.)
- Am besten per **LAN-Kabel**. Aus dem ausgeschalteten Zustand wecken WLAN-Karten fast nie.

### 3. BIOS/UEFI
- „Wake on LAN“, „Power On by PCI-E/PCI“, „Resume by PME“ o. ä. **an**.
- „ErP Ready“ / „EuP 2013“ / „Deep Sleep“ **aus** (sonst bekommt die Netzwerkkarte im ausgeschalteten Zustand keinen Strom).
- Nach einem Stromausfall (Steckdosenleiste aus) wecken viele Boards erst nach einmaligem Einschalten wieder.

### 4. Router
- **Keine Portfreigabe nötig.** Der Weck-Helfer schickt das Paket im Heimnetz.
- Bei Netzwerken mit getrennten WLAN/LAN-Segmenten (Gastnetz, Mesh mit Client-Isolation) muss das Handy im selben Netz wie der PC sein, damit es selbst wecken kann.
- FRITZ!Box: Alternativ kann die FRITZ!Box selbst per MyFRITZ-App wecken (Heimnetz → Netzwerk → Gerät → „Computer starten“). Das ist unabhängig von NOVA.

### 5. Weck-Helfer (nur für „PC starten“ von unterwegs)
Ein Gerät, das zu Hause immer an ist und Node.js ≥ 18 hat (Raspberry Pi, NAS, Heimserver). Einstellungen → Fernsteuerung → Weck-Helfer → **Einrichten** zeigt einmalig die Befehlszeile. Anleitung mit systemd-Dienst: `tools/nova-wake/README.md`. Docker nur mit `--network host`.

### 6. Relay aktualisieren
`server/relay` enthält die neuen Routen. Das Relay neu bauen und deployen (bei Coolify: Redeploy). Neue Datei auf dem Volume: `/data/remote.json` (nur Hashes). Prüfen: `GET /health`.

### 7. Handy
NOVA Companion 1.3.0 (neues APK über EAS). Startseite → „PC-Fernsteuerung“ oder im Chat „Fahr meinen PC herunter“.

## Discord-Abschlussrunde

1. NOVA spricht eine Ansage über das Relay (`POST /v1/voice/announce?stay=1`). Der Bot bleibt im Call.
2. NOVA spricht mit der eigenen Stimme: „Bevor ich gehe: Möchte mir noch jemand etwas mitteilen? Wenn ihr fertig mit eurer Nachricht seid, sagt bitte einfach: Das war's.“ (+ Hinweis „Was ihr jetzt sagt, schreibe ich für … auf.“, abschaltbar).
3. Das Relay nimmt nur Personen auf, die beim Ende der Frage im Call waren, je Person und Äußerung (Ende nach 1 s Pause), wandelt sie in 16-kHz-WAV und gibt sie NOVA. Danach wird das Audio dort gelöscht.
4. NOVA transkribiert lokal mit Parakeet (Offline-Spracherkennung), speichert nur den Text mit Name, Discord-ID, Server, Kanal, Zeit, und verwirft das Audio.
5. Endet eine Äußerung auf „Das war's“, „Das war es“, „Das war's von mir“, „Ich bin fertig“, „Mehr habe ich nicht“ … (Wortvergleich mit Toleranz für Erkennungsfehler, Füllwörter am Ende werden ignoriert, Verneinungen nicht), verabschiedet sich NOVA und der Bot geht.
6. Sonst: nach 30 s Stille (einstellbar 10–120 s) oder höchstens 120 s (einstellbar 30–300 s). Sicherheitsnetze auf dem Relay: NOVA meldet sich 30 s nicht → Bot geht; harte Grenze Höchstdauer + 60 s.

Voraussetzungen: Offline-Spracherkennung (Einstellungen → Sprache auf diesem PC) und der aktualisierte Relay. Fehlt eins davon, verhält sich NOVA wie bisher (Ansage, Bot geht).
