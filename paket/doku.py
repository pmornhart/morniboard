"""Erzeugt docs/MorniBoard-Doku.docx."""
from docx import Document
from docx.shared import Cm, Pt, RGBColor
from docx.enum.text import WD_ALIGN_PARAGRAPH
from pathlib import Path
D = Path(__file__).resolve().parent.parent / "docs"
d = Document()
for s in d.sections: s.left_margin = s.right_margin = Cm(2.2); s.top_margin = s.bottom_margin = Cm(2)
d.styles["Normal"].font.name = "Segoe UI"; d.styles["Normal"].font.size = Pt(10.5)
for n, g in (("Title", 28), ("Heading 1", 17), ("Heading 2", 13)):
    st = d.styles[n]; st.font.name = "Segoe UI"; st.font.size = Pt(g); st.font.color.rgb = RGBColor(0x1A, 0x1D, 0x1B)
def bild(n, t, b=16.5):
    d.add_picture(str(D / n), width=Cm(b)); d.paragraphs[-1].alignment = WD_ALIGN_PARAGRAPH.CENTER; d.paragraphs[-1].paragraph_format.keep_with_next = True
    p = d.add_paragraph(t); p.alignment = WD_ALIGN_PARAGRAPH.CENTER; p.runs[0].font.size = Pt(9); p.runs[0].italic = True
def punkte(*l, art="List Bullet"):
    for x in l: d.add_paragraph(x, style=art)
def tabelle(kopf, *zeilen, breiten):
    t = d.add_table(1, len(kopf), style="Light Grid Accent 1"); t.autofit = False
    for i, k in enumerate(kopf): t.rows[0].cells[i].text = k
    for z in zeilen:
        r = t.add_row().cells
        for i, x in enumerate(z): r[i].text = x
    for r in t.rows:
        for i, b in enumerate(breiten): r.cells[i].width = Cm(b)
    for r in t.rows[:-1]:
        for c in r.cells:
            for p in c.paragraphs: p.paragraph_format.keep_with_next = True
    d.add_paragraph()

d.add_picture(str(D / "logo.png"), width=Cm(2.6))
d.add_heading("MorniBoard", 0)
d.add_paragraph("Soundboard für Windows mit eigenem Mikrofon, Stream-Deck-Plugin und Import von MyInstants. Version 1.1.2, 27.12.2026.")
bild("board.png", "Das Soundboard mit einem importierten Board")
d.add_heading("Einrichten", 1)
punkte("MorniBoard.exe starten. Warnt Windows, auf „Weitere Informationen“ und „Trotzdem ausführen“ klicken.",
       "„Jetzt einrichten“ klicken und die Windows-Frage mit „Ja“ bestätigen.",
       "Im Stream-Deck-Programm „Installieren“ bestätigen.",
       "In Discord unter Sprache & Video das Eingabegerät auf „Default“ und die Rauschunterdrückung auf „Keine“ stellen.",
       "Voicemod beenden und aus dem Autostart nehmen, damit nicht zwei Programme um das Mikrofon streiten.", art="List Number")
bild("einrichten.png", "Die Einrichtung mit einem Klick", 14)
d.add_heading("Sounds holen", 1)
tabelle(("Weg", "So geht es", "Ergebnis"),
        ("Link kopieren", "Auf MyInstants einen Link kopieren", "Sound ist sofort im aktiven Board"),
        ("Ganze Seite", "Link einer Kategorie, Suche oder Trendliste kopieren", "Eigenes Board mit allen Sounds der Seite"),
        ("Suche", "Oben ein Wort eintippen, Sound anklicken", "Runder Knopf spielt ihn vorher nur dir vor"),
        ("Browser-Knopf", "Plus am Sound oder „Ganze Seite ins MorniBoard“", "Geht auch bei Profilen und Favoriten"),
        ("Eigene Datei", "MP3, WAV, OGG, FLAC oder M4A ins Fenster ziehen", "Sound im aktiven Board"), breiten=(3.2, 7.2, 6.2))
bild("suche.png", "Suche direkt in der App", 14)
bild("browser.png", "Die Plus-Knöpfe auf der MyInstants-Seite", 14)
d.add_heading("Stream Deck", 1)
tabelle(("Aktion", "Was sie tut"),
        ("Board-Platz", "Auf beliebig viele Tasten ziehen. Sie füllen sich von selbst mit dem aktiven Board."),
        ("Blättern", "Nächste oder vorige Sounds, danach das nächste Board."),
        ("Bestimmter Sound", "Spielt immer denselben Sound."),
        ("Alles stoppen", "Stoppt alle Sounds sofort."),
        ("Mikro stumm", "Schaltet nur deine Stimme stumm, Sounds laufen weiter."), breiten=(4.2, 12.4))
bild("streamdeck.png", "Ein Stream Deck mit 11 Board-Plätzen", 12)
d.add_heading("Warum deine Stimme nicht doppelt im Stream landet", 1)
d.add_paragraph("Discord nimmt beim Teilen von Ton alles auf, was andere Programme abspielen, egal auf welchem Gerät. Gibt ein Programm dein Mikrofon normal an ein virtuelles Gerät weiter, hören die Zuschauer dich zweimal. MorniBoard schreibt exklusiv ins virtuelle Kabel, am mitschneidbaren Windows-Mischer vorbei. Ob das bei dir klappt, misst der Knopf „Stream testen“ in den Einstellungen.")
bild("signalweg.png", "Weg von Stimme und Sounds")
d.add_heading("SteelSeries Sonar", 1)
d.add_paragraph("Sonar spielt deine gefilterte Stimme auf ein eigenes Gerät namens „SteelSeries Sonar - Microphone“. Discord schneidet beim Streamen auch dieses Gerät mit, und die Zuschauer hören dich doppelt. MorniBoard schaltet Discord genau dort stumm. Im Anruf hören dich alle normal weiter.")
punkte("Sonar und ClearCast anlassen, in Discord als Eingabegerät „Default“ lassen.",
       "MorniBoard nimmt das Sonar-Mikrofon, wenn es vorher der Windows-Standard war. Sonst in den Einstellungen unter „Mein Mikrofon“ auswählen.",
       "Der Schalter dafür erscheint in den Einstellungen, sobald Sonar läuft.")
d.add_heading("Einstellungen", 1)
bild("einstellungen.png", "Alles auf einen Blick", 12)
d.add_heading("Wenn etwas nicht klappt", 1)
tabelle(("Problem", "Lösung"),
        ("Andere hören keine Sounds", "Discord: Rauschunterdrückung auf „Keine“, Eingabegerät „Default“. Bei Push-to-Talk die Taste halten."),
        ("Andere hören mich nicht", "Einstellungen, „Mich selbst hören“: Hörst du dich dort, liegt es an Discord (Eingabegerät „Default“). Sonst: Läuft MorniBoard neben der Uhr? Steht unten „Mikro an“? In den Einstellungen das richtige Mikrofon wählen."),
        ("„Noch nicht eingerichtet“ bleibt stehen", "Windows einmal neu starten, dann „Neu einrichten“."),
        ("Ich höre die Sounds nicht", "Einstellungen, „Kopfhörer finden“: Geräte anklicken, bis es plingt."),
        ("Etwas anderes", "Einstellungen, „Es klappt etwas nicht?“, „Kopieren“: Bericht zum Weiterschicken."),
        ("Seite lässt sich nicht importieren", "Profile und Favoriten sperrt MyInstants für Programme. Den Browser-Knopf nehmen."),
        ("Stream-Test meldet doppelte Stimme", "Andere Programme schließen, die „CABLE Input“ benutzen, und MorniBoard neu starten."), breiten=(5.4, 11.2))
d.add_heading("Update und Entfernen", 1)
d.add_paragraph("MorniBoard besteht aus einer einzigen Datei, der MorniBoard.exe. Anleitung, Stream-Deck-Plugin und Browser-Erweiterung stecken darin. Neue Versionen meldet das Programm beim Start, ein Klick auf „Installieren“ in den Einstellungen genügt. Sounds und Einstellungen bleiben erhalten. Entfernen geht ebenfalls in den Einstellungen, danach ist dein echtes Mikrofon wieder eingestellt.")
d.add_paragraph("Das virtuelle Mikrofon ist VB-CABLE von VB-Audio (vb-cable.com). VB-CABLE ist Donationware, jede Spende ist willkommen. Sounds: Powered by Myinstants. MorniBoard gehört nicht zu MyInstants.\n\nVerfasst mit Claude 🤖")
d.save(D / "MorniBoard-Doku.docx")
