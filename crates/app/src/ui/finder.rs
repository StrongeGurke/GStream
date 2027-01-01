//! The search of the settings. `ENTRIES` lists every setting with the words somebody may look for;
//! the texts themselves are found in all languages. A hit leads to the section and to the setting
//! itself, which shows where it is with `mark_place`. A test compares the list with the code, so no
//! setting is missing and no hit leads nowhere.

use eframe::egui::{
    self, Align, Color32, Context, CursorIcon, Id, Key, Modifiers, Rect, RichText, Role, Sense,
    Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;

use super::settings::Section;
use super::widgets as w;
use super::{motion, symbol};
use crate::i18n::{self, mark, tr, tr_with};
use crate::theme::{self, alpha, regular, semibold};

const FIELD: &str = "settings-search";

struct Entry {
    section: Section,
    /// As the row or heading has it, in English. Empty for the section itself.
    title: &'static str,
    hint: &'static str,
    /// Other words for it in every language, and technical terms.
    words: &'static str,
    /// What to show instead where the setting only exists while this one is on.
    under: &'static str,
}

const fn at(
    section: Section,
    title: &'static str,
    hint: &'static str,
    words: &'static str,
) -> Entry {
    Entry {
        section,
        title,
        hint,
        words,
        under: "",
    }
}

impl Entry {
    /// False for what this build doesn't have.
    fn available(&self) -> bool {
        let android = cfg!(target_os = "android")
            && matches!(
                self.title,
                "HDR output" | "Smooth motion" | "Exclusive mode" | "GitHub, for updates"
            );
        self.section.available()
            && !android
            && (crate::pet::pack::HAS_PORING || self.title != "Poring comes to play")
    }

    const fn under(mut self, title: &'static str) -> Self {
        self.under = title;
        self
    }

    fn name(&self) -> &'static str {
        if self.title.is_empty() {
            self.section.name()
        } else {
            tr(self.title)
        }
    }
}

#[rustfmt::skip]
const ENTRIES: [Entry; 205] = [
    at(Section::Playback, "", "", "play wiedergabe lecture reproducción"),
    at(Section::Playback, mark("Streaming quality"), mark("“Original” plays files untouched and decodes them on this PC. Lower limits ask the server to convert."), "bitrate bandbreite bandwidth mbit débit velocidad auflösung resolution transcode transkodieren"),
    at(Section::Playback, mark("Choose the best version"), mark("When a title has several files, GStream compares them with your screen, graphics card, languages and connection. The menu of the player says why, and you can always pick another one."), "auto version datei file fichier archivo 4k remux quelle source").under("Streaming quality"),
    at(Section::Playback, mark("Sharpest picture"), "", "4k 1080p uhd resolution auflösung résolution resolución").under("Choose the best version"),
    at(Section::Playback, mark("Prefer small files"), mark("Among versions that suit equally well. For slow or metered connections."), "data saver datensparen datenvolumen mobile hotspot économie ahorro").under("Choose the best version"),
    at(Section::Playback, mark("Allow HEVC when converting"), mark("Better picture at the same bitrate, if the server can encode it."), "h265 x265 codec hevc").under("Streaming quality"),
    at(Section::Playback, mark("Play next episode automatically"), "", "autoplay binge nächste folge épisode suivante siguiente episodio"),
    at(Section::Playback, mark("Ask whether you are still watching"), mark("After three episodes without any input, the next one starts paused."), "still watching schläfst du noch da autoplay").under("Play next episode automatically"),
    at(Section::Playback, mark("Intros, recaps and ads"), mark("Needs media segments on the server."), "skip intro überspringen vorspann werbung passer générique saltar anuncios"),
    at(Section::Playback, mark("Credits and previews"), "", "skip outro abspann credits générique de fin créditos"),
    at(Section::Playback, mark("Skip back"), "", "seek zurückspulen rewind spulen reculer retroceder"),
    at(Section::Playback, mark("Skip forward"), "", "seek vorspulen spulen avancer avanzar"),
    at(Section::Playback, mark("Stream buffer"), mark("Kept in memory only. More helps on unstable connections."), "cache puffer ruckeln stutter mémoire tampon búfer memory"),
    at(Section::Playback, mark("Start videos in full screen"), "", "fullscreen vollbild plein écran pantalla completa"),
    at(Section::Server, "", "", "connection check analyse prüfen langsam slow bandwidth diagnose verbindung"),
    at(Section::Server, mark("Repackage files if needed"), mark("Costs the server little. Used only for files that can't be read directly, like disc folders."), "remux direct stream container"),
    at(Section::Server, mark("Convert video as a last resort"), mark("Heavy work for the server. Off means GStream never asks for it, except when you pick a lower quality."), "transcode transkodieren conversion transcodage"),
    at(Section::Video, "", "", "gpu grafik graphics"),
    at(Section::Video, mark("Hardware decoding"), mark("Automatic uses D3D11VA, which is zero-copy on NVIDIA, AMD and Intel, and falls back to the CPU for formats the GPU can't decode."), "gpu hwdec hardware acceleration hardwarebeschleunigung accélération matérielle aceleración d3d11va nvdec cuda dxva decoder"),
    at(Section::Video, mark("Last used decoder"), "", "hwdec gpu codec"),
    at(Section::Video, mark("Rendering quality"), mark("Scaling, debanding and tone mapping. Automatic picks what suits your GPU."), "gpu shader scaling tone mapping debanding skalierung rendu"),
    at(Section::Video, mark("AI upscaling"), mark("Sharpens low-resolution video in the graphics driver. Also has to be enabled in the driver's own settings."), "gpu rtx vsr super resolution hochskalieren ki ia fsr nvidia amd intel"),
    at(Section::Video, mark("Graphics card"), mark("Decodes and renders video. Applies to the next video."), "gpu grafikkarte adapter carte graphique tarjeta gráfica nvidia amd intel radeon geforce"),
    at(Section::Video, mark("HDR output"), mark("Uses HDR on displays that have it switched on in Windows. Otherwise HDR is tone mapped."), "hdr hdr10 dolby vision tone mapping bildschirm monitor display wide gamut"),
    at(Section::Video, mark("Smooth motion"), mark("Matches video to the display's refresh rate. Costs some GPU power."), "interpolation judder ruckeln refresh rate hz bildwiederholrate fréquence fluide"),
    at(Section::Video, mark("Performance profile"), "", "gpu benchmark optimieren optimize leistung automatisch"),
    at(Section::Audio, "", "", "sound ton klang son sonido"),
    at(Section::Audio, mark("Output"), "", "sound device lautsprecher kopfhörer speaker headphones ton gerät casque haut-parleur altavoces auriculares wasapi"),
    at(Section::Audio, mark("Exclusive mode"), mark("Bypasses the Windows mixer for bit-perfect sound. Other apps are silent meanwhile."), "wasapi bitperfect hifi dac"),
    at(Section::Audio, mark("Preferred language"), "", "tonspur audio track sprache dub synchronisation doublage doblaje"),
    at(Section::Audio, mark("Bitstream passthrough"), mark("Sends Dolby and DTS untouched to a receiver, including Atmos and DTS:X. Leave off for speakers and headphones."), "dolby atmos dts truehd receiver surround hdmi spdif eac3"),
    at(Section::Audio, mark("Downmix to stereo"), "", "surround 5.1 7.1 kopfhörer headphones casque auriculares"),
    at(Section::Audio, mark("Even out loudness"), mark("Raises quiet dialogue and tames explosions. Not available with passthrough."), "volume lautstärke normalize normalisieren nachtmodus night mode dialog leise volumen"),
    at(Section::Audio, mark("Songs without a gap"), mark("The next song is opened early and follows directly, as on albums that were made for it."), "gapless lückenlos pause sans blanc sin pausas musik"),
    at(Section::Audio, mark("Fade songs into each other"), mark("Two songs sound at once for this long. Only music, never films or audiobooks."), "crossfade überblenden fondu fundido musik"),
    at(Section::Audio, mark("Equalizer"), mark("Ten bands, preamp and presets. Not available with passthrough."), "eq bass treble höhen klang sound tiefen graves aigus agudos"),
    at(Section::Audio, mark("Keep playing similar music"), mark("Your server picks matching songs when the queue ends."), "radio autoplay instant mix empfehlungen"),
    at(Section::Subtitles, "", "", "caption cc sous-titres subtítulos"),
    at(Section::Subtitles, mark("Show subtitles"), "", "untertitel caption cc sous-titres subtítulos forced erzwungen"),
    at(Section::Subtitles, mark("Preferred language"), "", "untertitel sprache sous-titres subtítulos"),
    at(Section::Subtitles, mark("Size"), "", "untertitel schriftgröße font size taille tamaño"),
    at(Section::Subtitles, mark("Position"), mark("Lower values move subtitles up, e.g. out of black bars."), "untertitel höhe hauteur altura black bars"),
    at(Section::Subtitles, mark("Color"), "", "untertitel farbe colour couleur color"),
    at(Section::Subtitles, mark("Font"), "", "untertitel schrift schriftart typeface police fuente letra"),
    at(Section::Subtitles, mark("Bold"), "", "untertitel fett gras negrita"),
    at(Section::Subtitles, mark("Outline"), "", "untertitel kontur rand border contour contorno"),
    at(Section::Subtitles, mark("Dark background"), "", "untertitel hintergrund box fond fondo contrast kontrast"),
    at(Section::Subtitles, mark("Override styled subtitles"), mark("Forces this look on ASS subtitles, which can break signs and karaoke."), "ass ssa anime karaoke stil style"),
    at(Section::Interface, "", "", "ui oberfläche darstellung appearance look"),
    at(Section::Interface, mark("Language"), mark("Of this app. Titles and descriptions come from your server in its language."), "sprache langue idioma deutsch english français español german french spanish translation übersetzung"),
    at(Section::Interface, mark("Interface size"), "", "zoom scale skalierung größer dpi échelle escala schriftgröße text size"),
    at(Section::Interface, mark("Stupid Mode"), "", "joke spaß funny einfach erklären humor"),
    at(Section::Interface, mark("Theme"), mark("AMOLED is true black. Nekora is pink and a little bit cat, Biscuit is brown and a little bit dog."), "dark mode dunkel farbe color colour design aussehen appearance skin thème tema amoled nekora biscuit pink"),
    at(Section::Interface, mark("Theme effects"), mark("Paws and ears. Paws fly up when you click, unless motion is reduced."), "paws pfoten ohren cat katze chat gato pattes").under("Theme"),
    at(Section::Interface, mark("Stupid Mode examples"), "", "joke spaß").under("Stupid Mode"),
    at(Section::Interface, mark("Poster size"), "", "cover karten cards grid raster affiche cartel"),
    at(Section::Interface, mark("Scroll speed"), mark("How far the mouse wheel and the touchpad go, and how long a swipe keeps rolling."), "scrolling scrollen mausrad wheel touchpad swipe wischen défilement desplazamiento"),
    at(Section::Interface, mark("Reduce motion"), mark("Turns off page transitions, springs and the rotating spotlight."), "animation animationen bewegung effekte accessibility barrierefreiheit accessibilité accesibilidad transition motion sickness"),
    at(Section::Interface, mark("Setup"), mark("Goes through the first steps again. Accounts and settings stay as they are."), "wizard assistent einrichtung first start assistant configuration"),
    at(Section::Interface, mark("Report a problem"), mark("You see everything before it is shared."), "bug fehler feedback support hilfe help error github"),
    at(Section::Interface, mark("Keyboard shortcuts"), "", "tastatur hotkeys tastenkürzel tasten keys raccourcis clavier atajos teclado"),
    at(Section::Desktop, "", "", "taskbar controller notifications taskleiste benachrichtigungen"),
    at(Section::Desktop, mark("Taskbar"), "", ""),
    at(Section::Desktop, mark("Progress on the taskbar"), mark("Shows how far a title has played, also while the window is minimized."), "taskleiste fortschritt barre des tâches barra de tareas"),
    at(Section::Desktop, mark("Titles in the menu of the taskbar button"), mark("A right click there offers what you can go on with, what you played and your favorites. Windows keeps this list. It stays without titles while GStream has a PIN or hides titles from Windows."), "jump list sprungliste rechtsklick recent"),
    at(Section::Desktop, mark("Controller"), "", ""),
    at(Section::Desktop, mark("Use a controller"), mark("Xbox controllers and what behaves like one, and those of the PlayStation 4 and 5. Only read while GStream is in front."), "gamepad xbox playstation dualshock dualsense joystick manette mando pad"),
    at(Section::Desktop, mark("Notifications"), "", ""),
    at(Section::Desktop, mark("Notifications of Windows"), mark("Only while GStream runs and another window is in front. There is no service in the background."), "benachrichtigungen toast push alert meldung hinweis notifications notificaciones avis"),
    at(Section::Desktop, mark("A new version of GStream"), "", "benachrichtigung notification update").under("Notifications of Windows"),
    at(Section::Desktop, mark("Something you requested is there"), "", "benachrichtigung notification seerr request anfrage").under("Notifications of Windows"),
    at(Section::Desktop, mark("New titles in the library"), mark("When your server says so, at most every half hour."), "benachrichtigung notification neu bibliothek nouveau nuevo").under("Notifications of Windows"),
    at(Section::Desktop, mark("Try it"), mark("If nothing appears, Windows blocks notifications, for example while you don't want to be disturbed."), "benachrichtigung test notification").under("Notifications of Windows"),
    at(Section::Companion, "", "", "cat katze kater pet haustier tier animal chat gato poring mascot studio"),
    at(Section::Companion, mark("Pet"), mark("A small animal on the screen. Click it or press Ctrl+P for shortcuts and status. Carry, throw, stroke and double-click it."), "cat katze kater haustier tier animal mascot begleiter poring chat gato mascota compagnon mochi"),
    at(Section::Companion, mark("Let the theme choose"), mark("Every theme has a pet of its own."), "cat katze").under("Pet"),
    at(Section::Companion, mark("Add a pack"), mark("A .gspet file. It is checked completely before anything of it is used, and it can only contain pictures and their description."), "cat katze gspet install import datei file").under("Pet"),
    at(Section::Companion, mark("Let the pet answer questions"), mark("Off by default. When on, what you type goes to the model you choose below, and only then."), "ai ki llm chatgpt ollama claude assistant assistent ia chatbot openai"),
    at(Section::Companion, mark("Connect with"), "", "ai ki llm ollama server").under("Let the pet answer questions"),
    at(Section::Companion, mark("Start from"), mark("Local servers that speak the OpenAI protocol."), "ai ki llm ollama lm studio preset").under("Let the pet answer questions"),
    at(Section::Companion, mark("Address"), mark("Ends before /chat/completions. Online services need https://."), "ai ki llm url endpoint").under("Let the pet answer questions"),
    at(Section::Companion, mark("Model"), "", "ai ki llm gpt").under("Let the pet answer questions"),
    at(Section::Companion, mark("API key"), "", "ai ki llm token schlüssel clé clave").under("Let the pet answer questions"),
    at(Section::Companion, mark("Program"), mark("Full path to an .exe. It gets the question as input and prints the answer."), "").under("Let the pet answer questions"),
    at(Section::Companion, mark("Arguments"), mark("One per line. They are passed as they are, without a shell."), "").under("Let the pet answer questions"),
    at(Section::Companion, mark("Say what is open"), mark("Sends the name of the page and of what is playing along with a question."), "ai ki llm context kontext privacy").under("Let the pet answer questions"),
    at(Section::Companion, mark("Name"), "", "cat katze nom nombre").under("Pet"),
    at(Section::Companion, mark("Character"), mark("How often it gets up to something."), "cat katze personality persönlichkeit calm playful caractère").under("Pet"),
    at(Section::Companion, mark("Size"), mark("In whole pixels, so that it stays sharp."), "cat katze größe taille tamaño").under("Pet"),
    at(Section::Companion, mark("Speed"), "", "cat katze geschwindigkeit vitesse velocidad fps").under("Pet"),
    at(Section::Companion, mark("Position"), mark("Drag the pet to move it."), "cat katze ort place").under("Pet"),
    at(Section::Companion, mark("Animations"), mark("Also off while “Reduce motion” is on."), "cat katze bewegung").under("Pet"),
    at(Section::Companion, mark("Glances at the pointer"), mark("Only when it stays close, and never in a hurry."), "cat katze maus mouse cursor follow folgen souris ratón").under("Pet"),
    at(Section::Companion, mark("Shadow"), "", "cat katze schatten").under("Pet"),
    at(Section::Companion, mark("Hearts and notes"), mark("Small signs of what it feels."), "cat katze effekte effects particles partikel funken").under("Pet"),
    at(Section::Companion, mark("Walks around"), "", "cat katze laufen wandern roam").under("Pet"),
    at(Section::Companion, mark("Across the whole window"), mark("Otherwise it stays near its place."), "cat katze laufen").under("Walks around"),
    at(Section::Companion, mark("Takes naps"), "", "cat katze schlafen sleep dormir").under("Pet"),
    at(Section::Companion, mark("Dances to music"), "", "cat katze tanzen dance").under("Pet"),
    at(Section::Companion, mark("Poring comes to play"), mark("Hops along when you choose “Play together”."), "cat katze freund friend spielen").under("Pet"),
    at(Section::Companion, mark("Gives tips"), "", "cat katze hilfe help").under("Pet"),
    at(Section::Companion, mark("Stays during videos"), "", "cat katze film player").under("Pet"),
    at(Section::Companion, mark("Watch an animation"), "", "cat katze vorschau preview").under("Pet"),
    at(Section::Companion, mark("What it does on its own"), "", "cat katze mute disable").under("Pet"),
    at(Section::Companion, mark("Pet packs"), "", "cat katze gspet install skin import").under("Pet"),
    at(Section::Companion, mark("Assistant (optional)"), "", ""),
    at(Section::Discovery, "", "", "recommendations empfehlungen startseite home"),
    at(Section::Discovery, mark("Personal suggestions"), mark("Worked out on this PC from what your server says you watched, liked and marked as favorite, and from what you tell GStream here. Nothing of it is sent to anybody."), "recommendations empfehlungen vorschläge recommandations recomendaciones algorithm für dich"),
    at(Section::Discovery, mark("Refresh suggestions"), mark("They also follow by themselves after you watched something."), "recommendations empfehlungen neu laden reload").under("Personal suggestions"),
    at(Section::Discovery, mark("Popular titles without Seerr"), mark("Loads the lists of popular films and series from Stremio's public catalogue (cinemeta). It learns your IP address, nothing about you."), "trending cinemeta stremio beliebt populaire"),
    at(Section::Discovery, mark("Search the public catalogue too"), mark("Off by default: what you type in the search then also goes to Stremio's public catalogue. Your library and history never do."), "suche cinemeta stremio recherche búsqueda"),
    at(Section::Discovery, mark("Rows of the home page"), "", "startseite home reihen order reihenfolge accueil inicio sort sortieren"),
    at(Section::Discovery, mark("Your saved views"), "", "gespeicherte ansichten reihen pin startseite home vues vistas"),
    at(Section::Discovery, mark("Hidden genres"), "", "genre ausblenden block blockieren"),
    at(Section::Discovery, mark("What you said about titles"), "", "like dislike gefällt bewertung feedback"),
    at(Section::Discovery, mark("Forget everything"), mark("Opinions and hidden genres of this account. What you watched stays on your server."), "reset löschen zurücksetzen delete"),
    at(Section::Discovery, mark("Spotlight"), mark("The large pictures at the top."), "hero banner startseite home carousel"),
    at(Section::Requests, "", "", "seerr gelato overseerr jellyseerr anfragen services dienste plugin"),
    at(Section::Requests, mark("Gelato"), "", "plugin stremio torbox streams addon"),
    at(Section::Requests, mark("Seerr"), "", "overseerr jellyseerr request anfragen wünsche demande solicitud connect verbinden"),
    at(Section::Requests, mark("Address"), mark("Outside of your own network it has to start with https://."), "seerr url overseerr jellyseerr").under("Seerr"),
    at(Section::Requests, mark("With your Jellyfin account"), mark("Without a password: your server gives this Seerr a sign-in of its own, as if you signed in there."), "seerr sign in anmelden quick connect connexion login").under("Seerr"),
    at(Section::Requests, mark("User name"), mark("Your Jellyfin name, or the e-mail address of a Seerr account."), "").under("Seerr"),
    at(Section::Requests, mark("Password"), mark("Used once to sign in and not stored."), "").under("Seerr"),
    at(Section::Account, "", "", "user benutzer profil login konto"),
    at(Section::Account, mark("Add another account"), mark("Other servers or other people on this one."), "user benutzer konto server wechseln switch utilisateur usuario login"),
    at(Section::Account, mark("Quick Connect"), mark("Sign in another device by entering its code here."), "code device gerät login tv"),
    at(Section::Account, mark("Server settings"), mark("What only the web interface can change opens in your browser."), "dashboard admin verwaltung administration"),
    at(Section::Account, mark("Profile picture"), "", "avatar foto photo bild image"),
    at(Section::Account, mark("Password"), "", "passwort kennwort mot de passe contraseña change ändern"),
    at(Section::Privacy, "", "", "datenschutz tracking telemetry"),
    at(Section::Privacy, mark("No telemetry, no ads, no tracking"), mark("GStream has no server of its own and collects nothing."), "tracking datenschutz analytics werbung"),
    at(Section::Privacy, mark("Connections"), "", "network netzwerk verbindungen datenschutz"),
    at(Section::Privacy, mark("Your Jellyfin server"), "", "https encryption verschlüsselung"),
    at(Section::Privacy, mark("GitHub, for updates"), mark("One request per start for the latest version number."), "update version"),
    at(Section::Privacy, "Seerr", mark("Requests and who asked for what. GStream looks for it beside your server and connects it with your Jellyfin account, unless you disconnected it."), "requests anfragen"),
    at(Section::Privacy, mark("Stremio's public catalogue"), mark("Popular titles while there is no Seerr, and searches if you allow that. It sees your IP address, nothing about you."), "cinemeta stremio katalog catalogue"),
    at(Section::Privacy, mark("Posters of titles you don't have"), mark("Loaded from image.tmdb.org or Stremio when such titles are on screen. Nothing of yours is sent along."), "tmdb bilder images"),
    at(Section::Privacy, mark("Tor mode"), mark("Takes all of these through the Tor network. None of them learns your address."), "onion vpn proxy anonym"),
    at(Section::Privacy, mark("The pet's assistant"), mark("Sends your questions to the model chosen under Pet. Nothing goes there while off."), "ai ki llm"),
    at(Section::Privacy, mark("Report a problem"), mark("GStream sends nothing by itself. It opens GitHub, Telegram, Signal or your mail program when you ask."), "bug fehler support"),
    at(Section::Privacy, mark("What others can see"), "", ""),
    at(Section::Privacy, mark("Discord status"), mark("Hands what is playing to the Discord app on this PC, which shows it on your profile."), "rich presence"),
    at(Section::Privacy, mark("Show titles in Windows"), mark("Media keys work either way. Off hides what is playing from the lock screen and the volume overlay."), "media keys smtc lock screen sperrbildschirm medientasten"),
    at(Section::Privacy, mark("Tell the server this PC's name"), mark("Your server lists devices by name. Off shows “Windows PC” from the next start on."), "device name gerätename hostname"),
    at(Section::Privacy, mark("Own device name"), mark("What your server lists instead, from the next start on. Empty uses the choice above."), "device name gerätename pseudonym"),
    at(Section::Security, "", "", "pin lock https sicherheit"),
    at(Section::Security, mark("App lock"), "", "pin password sperre lock kennwort code verrouillage bloqueo"),
    at(Section::Security, mark("Change or remove"), mark("Enter the current PIN to remove the lock. Ctrl+L locks at once."), "pin lock sperre").under("Protect GStream with a PIN"),
    at(Section::Security, mark("Lock when idle"), mark("Not while something is playing."), "pin sperren timeout inaktiv").under("Protect GStream with a PIN"),
    at(Section::Security, mark("Lock when minimized"), "", "pin sperren tray").under("Protect GStream with a PIN"),
    at(Section::Security, mark("Protect GStream with a PIN"), mark("Asked at every start. At least 4 characters. It keeps others at this PC out of the app, not an administrator of the PC."), "lock sperren code password kennwort").under("App lock"),
    at(Section::Security, mark("Connections"), "", ""),
    at(Section::Security, mark("Only encrypted connections"), mark("Refuses servers without HTTPS outside your home network, so nobody on the way reads your password."), "https tls ssl verschlüsselung chiffrement cifrado"),
    at(Section::Security, mark("On this PC"), "", ""),
    at(Section::Security, mark("Hide from screen capture"), mark("Screenshots, recordings and screen sharing show nothing of this window."), "screenshot bildschirmaufnahme obs screen sharing teams stream capture"),
    at(Section::Security, mark("Sign out when closing"), mark("Ends the sessions on the server, so the next start asks for the password. Also when GStream restarts for an update."), "logout abmelden déconnexion cerrar sesión"),
    at(Section::Security, mark("Clear artwork and log when closing"), mark("Nothing about what you looked at stays on this PC."), "cache löschen spuren traces"),
    at(Section::Tor, "", "", "onion vpn anonym proxy privacy"),
    at(Section::Tor, mark("Protection"), "", ""),
    at(Section::Tor, mark("Kill switch"), mark("While Tor doesn't work, GStream stays offline until it does or you turn Tor mode off. Without it, Tor mode turns itself off after a while and tells you."), "onion vpn schutz leak offline"),
    at(Section::Tor, mark("Allow servers without encryption"), mark("Risky: the last relay could read your sign-in and everything you watch. Onion addresses never need this."), "http onion unsicher"),
    at(Section::Tor, mark("What it covers"), "", "onion anonym"),
    at(Section::Tor, mark("What it can't do"), "", "onion anonym limits"),
    at(Section::Discord, "", "", "rich presence status"),
    at(Section::Discord, mark("Template"), "", "rich presence vorlage"),
    at(Section::Discord, mark("Activity"), "", "rich presence watching listening"),
    at(Section::Discord, mark("First line"), "", ""),
    at(Section::Discord, mark("Second line"), "", ""),
    at(Section::Discord, mark("Name"), "", ""),
    at(Section::Discord, mark("In the member list"), mark("What follows your name there."), ""),
    at(Section::Discord, mark("Time"), "", ""),
    at(Section::Discord, mark("Text of the large picture"), "", ""),
    at(Section::Discord, mark("Text of the small picture"), "", ""),
    at(Section::Discord, mark("Leads to"), mark("Only shown when there is such a page."), ""),
    at(Section::Discord, mark("Buttons"), "", "rich presence link knopf"),
    at(Section::Discord, mark("Keep it private for now"), mark("Shows nothing until you turn this off or GStream ends."), "incognito inkognito rich presence hide verstecken"),
    at(Section::Discord, mark("Never name titles for adults"), mark("Goes by the age rating on your server, from 18 on. Titles without one aren't recognized."), "nsfw 18 fsk adult erwachsene"),
    at(Section::Discord, mark("Show while paused"), "", "rich presence pause"),
    at(Section::Discord, mark("Never in there"), mark("The address of your server, file paths, sign-in data and private links. GStream checks everything for them, your own texts included."), ""),
    at(Section::Discord, mark("Application ID"), "", "client id developer"),
    at(Section::Discord, mark("Make your own"), mark("Sign in to Discord's developer page, choose “New Application”, call it GStream and copy the Application ID from “General Information”."), ""),
    at(Section::Discord, mark("Preview"), "", "rich presence vorschau"),
    at(Section::Discord, mark("The same for everything"), mark("Otherwise movies, series, music and live TV each have their own look."), ""),
    at(Section::Discord, mark("Privacy"), "", ""),
    at(Section::Discord, mark("Application"), "", ""),
    at(Section::Trakt, "", "", "scrobble watched history"),
    at(Section::Trakt, mark("Libraries for Trakt"), "", "scrobble sync watched"),
    at(Section::Trakt, mark("Sync, for everybody on the server"), "", "scrobble synchronisieren import export"),
    at(Section::Trakt, mark("Recommended by Trakt"), "", "empfehlungen"),
    at(Section::Trakt, mark("Who sees what"), "", ""),
    at(Section::Data, "", "", "cache storage speicher log export"),
    at(Section::Data, mark("Stored on this PC"), "", "cache speicher storage speicherplatz disk stockage almacenamiento"),
    at(Section::Data, mark("Artwork limit"), "", "cache bilder images speicherplatz limit"),
    at(Section::Data, mark("Export settings"), mark("A file in Downloads with your choices. No accounts, keys or tokens."), "backup sichern sauvegarde copia einstellungen"),
    at(Section::Data, mark("Help with problems"), "", ""),
    at(Section::Data, mark("Diagnostic report"), mark("Version, hardware, settings and the log, with names, addresses and ids removed. You see it before you share it."), "log debug support fehler bug diagnose"),
    at(Section::Data, mark("Remove"), "", "uninstall deinstallieren löschen reset delete zurücksetzen désinstaller desinstalar"),
    at(Section::Updates, "", "", "version changelog release aktualisieren"),
    at(Section::Updates, mark("Look for updates"), mark("Asks GitHub once per start, through Tor if Tor mode is on. It never downloads anything by itself."), "version aktualisieren mise à jour actualizar github"),
    at(Section::Updates, mark("Get updates ready by themselves"), mark("Loads and checks a new version as soon as it is found, and says so. Installing it still takes your click."), "auto update automatisch installieren install").under("Look for updates"),
    at(Section::Updates, mark("Version history"), "", "changelog neuigkeiten what's new"),
    at(Section::About, "", "", "version license lizenz info"),
    at(Section::About, mark("Graphics"), "", "gpu grafikkarte"),
    at(Section::About, mark("Open source"), mark("Playback by mpv and FFmpeg (LGPL). UI by egui and wgpu. Font: Inter. Icons: Phosphor."), "license lizenz mpv ffmpeg credits"),
];

/// Lowercase without accents. German umlauts also count in their other spelling, see `folded`.
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .flat_map(|c| {
            let (a, b) = match c {
                'ä' | 'à' | 'á' | 'â' => ('a', None),
                'ö' | 'ó' | 'ô' => ('o', None),
                'ü' | 'ù' | 'ú' | 'û' => ('u', None),
                'é' | 'è' | 'ê' | 'ë' => ('e', None),
                'í' | 'î' | 'ï' => ('i', None),
                'ç' => ('c', None),
                'ñ' => ('n', None),
                'ß' => ('s', Some('s')),
                'œ' => ('o', Some('e')),
                '’' | '\'' => (' ', None),
                c => (c, None),
            };
            [Some(a), b].into_iter().flatten()
        })
        .collect()
}

/// `ae` for `ä` and so on, for keyboards without them.
fn folded(text: &str) -> String {
    let long = text.to_lowercase().replace('ä', "ae").replace('ö', "oe");
    plain(&long.replace('ü', "ue"))
}

fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '.')
        .map(|w| w.trim_matches('.'))
        .filter(|w| !w.is_empty())
}

/// Whether one letter is wrong, missing, too many or swapped with the next.
fn nearly(typed: &[char], word: &[char]) -> bool {
    let same = typed.iter().zip(word).take_while(|(a, b)| a == b).count();
    let (a, b) = (&typed[same..], &word[same..]);
    // The rest of the word may still be typed.
    let begins = |a: &[char], b: &[char]| b.starts_with(a);
    a.is_empty()
        || begins(&a[1..], b)
        || (!b.is_empty() && (begins(&a[1..], &b[1..]) || begins(a, &b[1..])))
        || (a.len() > 1 && b.len() > 1 && a[0] == b[1] && a[1] == b[0] && begins(&a[2..], &b[2..]))
}

/// How well a typed word fits a text, 0 if it doesn't.
fn fit(typed: &str, text: &str) -> u32 {
    let mut best = 0;
    for (n, word) in split(text).enumerate() {
        let points = if word == typed {
            if n == 0 { 12 } else { 11 }
        } else if word.starts_with(typed) {
            if n == 0 { 10 } else { 9 }
        } else if typed.len() >= 4 && word.contains(typed) {
            // Parts of German compounds.
            6
        } else {
            let (a, b): (Vec<char>, Vec<char>) = (typed.chars().collect(), word.chars().collect());
            u32::from(a.len() >= 5 && b.len() >= 4 && a[0] == b[0] && nearly(&a, &b)) * 2
        };
        best = best.max(points);
    }
    best
}

/// What a setting is searched in, with the weight of each part.
fn texts(e: &Entry, current: usize) -> Vec<(String, u32)> {
    let languages = 0..i18n::LANGUAGES;
    let mut out = Vec::new();
    for n in languages {
        // What is on the screen counts a little more than other languages.
        let more = u32::from(n == current);
        for (text, weight) in [
            (e.title, 80),
            (e.section.label(), if e.title.is_empty() { 90 } else { 12 }),
            (e.hint, 10),
        ] {
            let text = i18n::in_language(n, text);
            for spelled in [plain(text), folded(text)] {
                out.push((spelled, weight + more));
            }
        }
    }
    for spelled in [plain(e.words), folded(e.words)] {
        out.push((spelled, 40));
    }
    out.dedup();
    out
}

/// The places in `ENTRIES` that fit, the best first within their section and the section with the
/// best one first. Every word has to be found somewhere. `current` is the language on the screen.
fn search(typed: &str, current: usize) -> Vec<(Section, Vec<usize>)> {
    let typed = plain(typed);
    let words: Vec<&str> = split(&typed).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u32, usize)> = (ENTRIES.iter().enumerate())
        .filter(|(_, e)| e.available())
        .filter_map(|(i, e)| {
            let texts = texts(e, current);
            // Whoever types a subject is served best with everything about it.
            let mut sum = if e.title.is_empty() { 50 } else { 0 };
            for word in &words {
                let best = texts.iter().map(|(t, weight)| fit(word, t) * weight).max();
                match best {
                    Some(points) if points > 0 => sum += points,
                    _ => return None,
                }
            }
            Some((sum, i))
        })
        .collect();
    found.sort_by_key(|(points, i)| (std::cmp::Reverse(*points), *i));
    let mut out: Vec<(Section, Vec<usize>)> = Vec::new();
    for (_, i) in found.into_iter().take(40) {
        let section = ENTRIES[i].section;
        match out.iter_mut().find(|(s, _)| *s == section) {
            Some((_, list)) => list.push(i),
            None => out.push((section, vec![i])),
        }
    }
    out
}

// --- The way to a setting ---

/// The setting somebody is on the way to.
#[derive(Clone, Default)]
struct Target {
    title: &'static str,
    under: &'static str,
    asked: f64,
    /// When it was first seen, and when it was scrolled to for good.
    seen: Option<f64>,
    settled: bool,
}

/// Settings load and float in, so the place may still move a little.
const SETTLE: f64 = 0.35;
/// Not there after this long: the one it depends on is shown.
const MISSING: f64 = 0.5;
const GLOW: f64 = 2.6;

fn target() -> Id {
    Id::unique("settings-target")
}

/// Rows and headings of the settings call this with their title and place.
pub fn mark_place(ui: &Ui, title: &str, rect: Rect) {
    let ctx = ui.ctx();
    let Some(mut t) = ctx.data(|d| d.get_temp::<Target>(target())) else {
        return;
    };
    let now = ctx.input(|i| i.time);
    let this = tr(t.title) == title;
    let instead =
        !t.under.is_empty() && t.seen.is_none() && now - t.asked > MISSING && tr(t.under) == title;
    if !this && !instead {
        return;
    }
    if instead {
        t.title = t.under;
    }
    let seen = *t.seen.get_or_insert(now);
    let age = now - seen;
    if age == 0.0 || (age > SETTLE && !t.settled) {
        t.settled = age > 0.0;
        ui.scroll_to_rect(rect.expand(30.0), Some(Align::Center));
    }
    if age >= GLOW {
        ctx.data_mut(|d| d.remove::<Target>(target()));
        return;
    }
    ctx.data_mut(|d| d.insert_temp(target(), t));
    let k = if motion::still() {
        1.0
    } else {
        let (come, go) = (age / 0.22, (GLOW - age) / 0.7);
        theme::ease_out(come.min(go) as f32)
    };
    let around = rect.expand(2.0);
    let p = ui.painter();
    p.rect_filled(around, 19.0, alpha(theme::accent(), 0.1 * k));
    let line = Stroke::new(1.5, alpha(theme::accent(), 0.85 * k));
    p.rect_stroke(around, 19.0, line, StrokeKind::Outside);
    if motion::still() {
        let until = if t_settles(age) { SETTLE + 0.01 } else { GLOW };
        ctx.request_repaint_after_secs((until - age) as f32);
    } else {
        ctx.request_repaint();
    }
}

fn t_settles(age: f64) -> bool {
    age <= SETTLE
}

/// While a setting that was asked for hasn't turned up, there have to be frames to look for it.
fn wait_for_target(ctx: &Context) {
    let Some(t) = ctx.data(|d| d.get_temp::<Target>(target())) else {
        return;
    };
    let age = ctx.input(|i| i.time) - t.asked;
    if t.seen.is_none() {
        if age > 3.0 {
            ctx.data_mut(|d| d.remove::<Target>(target()));
        } else {
            ctx.request_repaint_after_secs(0.1);
        }
    }
}

// --- The field and its results ---

#[derive(Default)]
pub struct Finder {
    text: String,
    /// What `hits` belong to.
    searched: String,
    hits: Vec<(Section, Vec<usize>)>,
    /// Which one the keyboard is at, counted over all sections.
    on: usize,
    focus: bool,
    /// Enter was pressed.
    go: bool,
    moved: bool,
}

impl Finder {
    fn focused(ctx: &Context) -> bool {
        ctx.memory(|m| m.has_focus(Id::unique(FIELD)))
    }

    pub fn is_open(&self) -> bool {
        !self.text.trim().is_empty()
    }

    fn close(&mut self, ctx: &Context) {
        *self = Self::default();
        ctx.memory_mut(|m| m.surrender_focus(Id::unique(FIELD)));
    }

    /// Call before the app looks at the keys. Ctrl+F a second time is the search for titles.
    pub fn keys(&mut self, ctx: &Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let focused = Self::focused(ctx);
        let pressed = |m: Modifiers, k| ctx.input_mut(|i| i.consume_key(m, k));
        if (!focused && pressed(Modifiers::COMMAND, Key::F))
            || (!typing && pressed(Modifiers::NONE, Key::Slash))
        {
            // The slash itself isn't meant as text.
            ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::Text(t) if t == "/"))
            });
            self.focus = true;
        }
        if (focused || self.is_open()) && pressed(Modifiers::NONE, Key::Escape) {
            self.close(ctx);
        }
        if focused && self.is_open() {
            let count: usize = self.hits.iter().map(|(_, l)| l.len()).sum();
            if pressed(Modifiers::NONE, Key::ArrowDown) {
                (self.on, self.moved) = ((self.on + 1).min(count.saturating_sub(1)), true);
            }
            if pressed(Modifiers::NONE, Key::ArrowUp) {
                (self.on, self.moved) = (self.on.saturating_sub(1), true);
            }
            self.go |= pressed(Modifiers::NONE, Key::Enter);
        }
    }

    pub fn field(&mut self, ui: &mut Ui, width: f32) {
        let (rect, r) = ui.allocate_exact_size(vec2(width, 42.0), Sense::click());
        let id = Id::unique(FIELD);
        let lit = ui.ctx().animate_bool_with_time(
            id.with("lit"),
            Self::focused(ui.ctx()),
            motion::secs(0.16),
        );
        let p = ui.painter();
        let rest = Color32::from_white_alpha(24);
        let line = rest.lerp_to_gamma(alpha(theme::accent(), 0.8), lit);
        let fill = theme::surface().lerp_to_gamma(theme::raised(), lit);
        p.rect_filled(rect, 21.0, fill);
        p.rect_stroke(rect, 21.0, Stroke::new(1.0, line), StrokeKind::Inside);
        let glyph = pos2(rect.left() + 22.0, rect.center().y);
        let color = theme::muted().lerp_to_gamma(theme::text(), lit);
        symbol::paint(p, glyph, icon::MAGNIFYING_GLASS, regular(17.0), color);
        let inner = rect.with_min_x(rect.left() + 40.0).shrink2(vec2(2.0, 5.0));
        let clear = !self.text.is_empty();
        let inner = inner.with_max_x(rect.right() - if clear { 40.0 } else { 14.0 });
        let edit = egui::TextEdit::singleline(&mut self.text)
            .id(id)
            .hint_text(RichText::new(tr("Search the settings")).color(theme::faint()))
            .frame(egui::Frame::NONE)
            .font(regular(14.5))
            .align(egui::Align2::LEFT_CENTER);
        let field = ui.place(inner, edit);
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, tr("Search the settings")));
        if std::mem::take(&mut self.focus) || r.clicked() {
            field.request_focus();
            // The page may be scrolled down.
            field.scroll_to_me(None);
        }
        if clear {
            let at = Rect::from_center_size(
                pos2(rect.right() - 21.0, rect.center().y),
                egui::Vec2::splat(30.0),
            );
            let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(at));
            if w::round(&mut corner, icon::X, tr("Clear"), 30.0, false).clicked() {
                self.close(ui.ctx());
                self.focus = true;
            }
        }
        if self.text != self.searched {
            self.hits = search(&self.text, i18n::current());
            self.searched.clone_from(&self.text);
            self.on = 0;
        }
        wait_for_target(ui.ctx());
    }

    /// Everything that fits. Returns the section once something was chosen.
    pub fn results(&mut self, ui: &mut Ui) -> Option<Section> {
        if self.hits.is_empty() {
            let text = tr_with("Nothing found for “{text}”", &[("text", &self.text.trim())]);
            let hint = tr("Try another word, for example what the setting is about.");
            w::empty(ui, icon::MAGNIFYING_GLASS, &text, hint);
            return None;
        }
        let (go, moved) = (
            std::mem::take(&mut self.go),
            std::mem::take(&mut self.moved),
        );
        let mut chosen = None;
        let mut n = 0;
        for (section, list) in &self.hits {
            ui.add_space(6.0);
            ui.label(
                RichText::new(section.name())
                    .font(semibold(13.0))
                    .color(theme::muted()),
            );
            for i in list {
                let e = &ENTRIES[*i];
                let on = n == self.on;
                let r = motion::staggered(ui, "settings-hits", n, |ui| hit(ui, e, on));
                if on && moved {
                    r.scroll_to_me(None);
                }
                if r.clicked() || (on && go) {
                    chosen = Some(e);
                }
                n += 1;
            }
        }
        let e = chosen?;
        let ctx = ui.ctx();
        let asked = ctx.input(|i| i.time);
        ctx.data_mut(|d| {
            d.remove::<Target>(target());
            if !e.title.is_empty() {
                let t = Target {
                    title: e.title,
                    under: e.under,
                    asked,
                    ..Default::default()
                };
                d.insert_temp(target(), t);
            }
        });
        let section = e.section;
        self.close(ctx);
        ctx.request_repaint();
        Some(section)
    }
}

fn hit(ui: &mut Ui, e: &Entry, on: bool) -> egui::Response {
    let hint = tr(e.hint);
    let height = if hint.is_empty() { 44.0 } else { 58.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let lit = ui.ctx().animate_bool(r.id, r.hovered() || on);
    let p = ui.painter();
    p.rect_filled(
        rect,
        16.0,
        theme::surface().lerp_to_gamma(theme::hover(), lit),
    );
    if on {
        let line = Stroke::new(1.0, alpha(theme::accent(), 0.5 * lit));
        p.rect_stroke(rect, 16.0, line, StrokeKind::Inside);
    }
    if r.hovered() {
        motion::edge_glow(p, rect, 16.0, lit);
    }
    w::focus_ring(p, &r, rect, 16.0);
    let width = rect.width() - 76.0;
    let title = w::layout(p, e.name(), semibold(14.5), theme::text(), width, 1);
    let below =
        (!hint.is_empty()).then(|| w::layout(p, hint, regular(12.5), theme::muted(), width, 1));
    let all = title.size().y + below.as_ref().map_or(0.0, |b| b.size().y + 3.0);
    let mut at = pos2(rect.left() + 20.0, rect.center().y - all / 2.0);
    let step = title.size().y + 3.0;
    p.galley(at, title, theme::text());
    if let Some(b) = below {
        at.y += step;
        p.galley(at, b, theme::muted());
    }
    let arrow = pos2(rect.right() - 26.0 + 4.0 * lit, rect.center().y);
    let color = theme::faint().lerp_to_gamma(theme::text(), lit);
    symbol::paint(p, arrow, icon::CARET_RIGHT, regular(15.0), color);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, e.name()));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best(typed: &str, language: usize) -> (Section, &'static str) {
        let e = &ENTRIES[search(typed, language)
            .first()
            .unwrap_or_else(|| panic!("{typed}"))
            .1[0]];
        (e.section, e.title)
    }

    fn has(typed: &str, section: Section, title: &str) -> bool {
        let all = search(typed, 0);
        (all.iter().flat_map(|(_, l)| l))
            .any(|i| ENTRIES[*i].section == section && ENTRIES[*i].title == title)
    }

    #[test]
    fn finds_by_words_that_are_not_in_the_title() {
        for language in 0..i18n::LANGUAGES {
            let best = |typed| best(typed, language);
            assert_eq!(best("HDR"), (Section::Video, "HDR output"));
            assert_eq!(best("Tor"), (Section::Tor, ""));
            assert_eq!(best("Untertitel").0, Section::Subtitles);
            assert_eq!(best("Katze").0, Section::Companion);
            assert_eq!(best("Benachrichtigungen").0, Section::Desktop);
            assert_eq!(best("Hardwarebeschleunigung").1, "Hardware decoding");
            assert!(has("GPU", Section::Video, "Hardware decoding"));
            assert!(has("GPU", Section::Video, "Graphics card"));
            assert_eq!(best("GPU").0, Section::Video);
            for (typed, title) in [
                ("crossfade", "Fade songs into each other"),
                ("überblenden", "Fade songs into each other"),
                ("ueberblenden", "Fade songs into each other"),
                ("raccourcis clavier", "Keyboard shortcuts"),
                ("atajos de teclado", "Keyboard shortcuts"),
                ("dualsense", "Use a controller"),
                ("gapless", "Songs without a gap"),
                ("lautstärke", "Even out loudness"),
                ("startseite reihen", "Rows of the home page"),
                // One letter wrong, missing or swapped.
                ("equalzier", "Equalizer"),
                ("telmetry", "No telemetry, no ads, no tracking"),
            ] {
                assert_eq!(best(typed).1, title, "{typed}");
            }
        }
        assert!(search("xylophon qwertz", 0).is_empty());
        assert!(search("  ", 0).is_empty());
    }

    #[test]
    fn short_words_do_not_find_the_middle_of_others() {
        // "Monitor" and "history" contain it.
        assert!(!has("tor", Section::Updates, "Version history"));
        assert!(!has("tor", Section::Video, "HDR output"));
    }

    /// Types, chooses with the keyboard and draws the row that was chosen.
    #[test]
    fn enter_leads_to_the_setting_and_then_it_is_quiet() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut f = Finder::default();
        let mut section = None;
        let mut frame = |f: &mut Finder, n: usize, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))),
                time: Some(n as f64 / 60.0),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                f.keys(&ui.ctx().clone());
                f.field(ui, 300.0);
                if f.is_open() {
                    section = f.results(ui).or(section);
                } else {
                    super::super::settings::row(ui, "HDR output", "", |_| {});
                }
            });
            out.textures_delta.clear();
            (
                out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
                section,
            )
        };
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(&mut f, 0, vec![key(Key::F, Modifiers::COMMAND)]);
        frame(&mut f, 1, vec![]);
        frame(&mut f, 2, vec![egui::Event::Text("gpu".into())]);
        assert!(f.is_open());
        frame(&mut f, 3, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        assert_eq!(f.on, 1);
        f.text = "hdr".into();
        frame(&mut f, 4, vec![]);
        assert_eq!(f.on, 0);
        let (_, section) = frame(&mut f, 5, vec![key(Key::Enter, Modifiers::NONE)]);
        assert_eq!(section, Some(Section::Video));
        assert!(!f.is_open());
        let shown = |ctx: &Context| ctx.data(|d| d.get_temp::<Target>(target())).is_some();
        frame(&mut f, 6, vec![]);
        assert!(shown(&ctx));
        let mut last = std::time::Duration::ZERO;
        for n in 7..200 {
            last = frame(&mut f, n, vec![]).0;
        }
        assert!(
            !shown(&ctx) && last > std::time::Duration::from_secs(1),
            "{last:?}"
        );
        // Escape clears what was typed.
        f.text = "x".into();
        frame(&mut f, 201, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(!f.is_open());
    }

    /// Every row and heading with a fixed title is in the list, and the list has nothing else.
    #[test]
    fn the_list_and_the_code_agree() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let files = [
            "settings", "analyzer", "studio", "taste", "requests", "profile", "privacy",
            "security", "tor", "discord", "trakt", "update", "desktop", "hardware",
        ];
        let code: String = files
            .iter()
            .map(|f| {
                let code = std::fs::read_to_string(dir.join(format!("{f}.rs"))).unwrap();
                code.split("#[cfg(test)]").next().unwrap().to_owned()
            })
            .collect();
        let flat = code.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut missing = Vec::new();
        for call in ["row(", "switch(", "select(", "heading("] {
            for (i, _) in flat.match_indices(call) {
                let before = flat[..i].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let rest = flat[i + call.len()..].trim_start();
                let Some(rest) = rest.strip_prefix("ui, tr(") else {
                    continue;
                };
                let Some(title) = rest.trim_start().strip_prefix('"') else {
                    continue;
                };
                let title = title.split('"').next().unwrap();
                if !LEFT_OUT.contains(&title) && !ENTRIES.iter().any(|e| e.title == title) {
                    missing.push(title.to_owned());
                }
            }
        }
        assert!(missing.is_empty(), "not in the list: {missing:#?}");
        for e in ENTRIES.iter().filter(|e| !e.title.is_empty()) {
            assert!(
                flat.contains(&format!("\"{}\"", e.title)),
                "gone: {}",
                e.title
            );
            if !e.under.is_empty() {
                let same = |o: &Entry| o.section == e.section && o.title == e.under;
                assert!(ENTRIES.iter().any(same), "{} under {}", e.title, e.under);
            }
        }
        // Each once.
        for (n, e) in ENTRIES.iter().enumerate() {
            let same = |o: &Entry| o.section == e.section && o.title == e.title;
            assert!(!ENTRIES[..n].iter().any(same), "twice: {}", e.title);
        }
        for s in Section::ALL {
            assert!(ENTRIES.iter().any(|e| e.section == s && e.title.is_empty()));
        }
    }

    /// Rows that only say something about the row before.
    const LEFT_OUT: [&str; 1] = ["Connected with"];
}
