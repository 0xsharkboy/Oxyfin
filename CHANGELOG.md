# Changelog

All notable changes to Oxyfin. Generated from the commit messages with [git-cliff](https://git-cliff.org).

## 1.5.0 (2027-01-01)

### Features

- **ui**: give the window the app icon
- **ui**: show the pause indicator for the space bar and skips
- **core**: save the theme choice
- **ui**: add a light palette to the theme
- **ui**: draw icons in the color of the theme
- **ui**: keep controls over artwork dark in every theme
- **ui**: choose a dark or light theme
- **core**: save the accent color
- **ui**: add six accent colors to the theme
- **ui**: choose the accent color
- **ui**: show what the volume, mute, speed and chapter keys change
- **ui**: keep the screen awake on Windows and macOS
- **ui**: open the search from any screen with Ctrl+F

### Bug fixes

- **repo**: bundle libxkbcommon-x11 in the AppImage
- **api**: sign in at the address the server redirects to
- **player**: open a file with the wanted tracks
- **core**: stop waiting for subtitle files when a video opens
- **core**: tell a locked keyring from a missing token
- **core**: keep the settings through a power cut
- **core**: set a damaged track memory aside
- **core**: match a remembered language in any code form
- **core**: keep the in-progress filter below the URL limit
- **core**: list the box sets once and keep them between launches
- **deps**: update zbus to 5.19.3
- **ui**: unmute when the volume is raised
## 1.4.0 (2026-12-30)

### Features

- **ui**: sort the settings by category

### Bug fixes

- **player**: draw plain subtitles with the bundled Inter font
- **ci**: pass the clippy lints of Rust 1.101
- **ui**: draw JPEG images stored as one scan per color
## 1.3.0 (2026-12-23)

### Features

- **seerr**: add the Seerr client crate
- **seerr**: sign in with Quick Connect or a password
- **seerr**: read titles and what the account may do with them
- **seerr**: request, cancel and delete titles
- **core**: keep the connection of an integration
- **core**: cache images from other sources
- **ui**: connect a Seerr server in the settings
- **ui**: let a card carry a badge
- **ui**: add the Requests tab
- **ui**: request movies and seasons
- **ui**: cancel requests and delete their media
- **ui**: show titles missing from the library in search

### Bug fixes

- **seerr**: report a deletion answered "not found"
- **seerr**: escape the asterisks of a search
- **ui**: follow what the user asked Seerr for
- **ci**: give the macOS disk image an explicit size
## 1.2.0 (2026-12-22)

### Features

- **player**: take the demuxer cache sizes from the options
- **core**: report how far the stream is buffered
- **core**: add a buffer size preference for the player cache
- **ui**: let the user pick the buffer size
- **ui**: show the buffered range on the seek bar
- **ui**: name the title in the Discord status
- **ui**: offer a button to the Oxyfin page in the Discord activity
- **ui**: show the TMDB poster in the Discord activity
- **ui**: link the Oxyfin badge of the Discord activity to its page

### Bug fixes

- **core**: apply a new buffer size without restarting the player
- **ui**: look up the activity poster only in builds with mpv
- **ui**: stop re-uploading the trickplay sheet on every seek bar hover
- **ui**: keep the next episode thumbnail out of the countdown updates
## 1.1.1 (2026-12-19)

### Bug fixes

- **core**: await an external subtitle that is still being added
- **core**: ignore track lists read before the external subtitles
- **core**: show an error when the server cannot convert a video
- **core**: tell a lost server from a failed conversion, do not retry it
## 1.1.0 (2026-12-18)

### Features

- **api**: ask for a conversion that encodes the video again
- **player**: report decoded pictures and missing video decoders

### Bug fixes

- **api**: let the player load PGS files beside the video
- **core**: show PGS subtitle files beside the video in direct play
- **core**: burn image subtitles into a conversion
- **core**: burn a VobSub file beside the video in direct play
- **core**: ignore track picks after the end of the item
- **core**: detect a video mpv cannot decode and convert it on request
- **ui**: offer to convert a video that cannot be decoded
- **core**: offer to encode the video again whenever it was not yet
- **ui**: keep the conversion offer under other notices
- **player**: stream https over tls 1.3 in the macos libmpv
- **player**: verify macos streams against the roots the keychain trusts
- **player**: follow the keychain trust settings for tls exactly
- **player**: name the security status codes the keychain export matches
- **player**: fail closed on malformed trust settings
## 1.0.0 (2026-12-15)

### Features

- **core**: offer stable versions only stable releases

### Security

- **repo**: fuller issue templates and a security policy
## 0.2.3 (2026-12-15)

### Features

- **api**: read the newest Oxyfin release from GitHub
- **core**: remember the update check choice and decide when to check
- **core**: save the update check state through the session manager
- **ui**: ask to check for updates and announce new versions

### Bug fixes

- **ui**: harden the update check edges
- **core**: announce only three-part release versions
## 0.2.2 (2026-12-14)

### Features

- **player**: log whether video is drawn through EGL or GLX
- **deps**: draw through EGL on X11 with a patched glutin-winit

### Bug fixes

- **ui**: log the window's windowing system apart from the session
- **player**: keep the last video pipeline for the closing log line
## 0.2.0 (2026-12-13)

### Features

- **player**: load a user mpv.conf from the config directory
- **ui**: log the video pipeline and show the display refresh rate
- **player**: add system media controls for Windows and macOS
- **ui**: show the playback in the Windows and macOS media controls
- **player**: forward mpv warnings and errors to the app log
- **player**: log the video pipeline once the first frame is shown

### Bug fixes

- **deps**: update pin-project-lite, whose 0.2.17 was yanked
- **ui**: keep the genre chips of the hover card inside it
- **ui**: centre the player title on its back button
- **ui**: give the top bar the same space below its content as above
- **core**: list one episode per series in continue watching
- **ui**: open the context menu at once with what the card knows
- **ui**: keep the hover outline on the card whose menu is open
- **deps**: update serde_json for RUSTSEC-2026-0649 and 0650
- **ui**: open no console window with the Windows release build
- **deps**: update serde, whose 1.0.229 was yanked
- **deps**: update owned_ttf_parser and ab_glyph, as 0.25.1 was yanked

### Performance

- **api**: capitalize JSON keys while decoding, without a value tree
- **core**: share image downloads and keep the memory LRU cheap
- **core**: read the saved pages in one pass
- **ui**: decode images straight into Slint buffers, without alpha
- **ui**: find library cards by index instead of scanning the grid
- **ui**: request backdrops at a few common widths
- **ui**: run the runtime on at most four worker threads
- **player**: cap the demuxer cache of network streams
- **player**: skip the full downscaling pass on Windows
## 0.1.0 (2026-11-29)

### Features

- **api**: add errors, JSON normalization and versions
- **api**: add client identity and value types
- **api**: add server connection and sessions
- **api**: add quick connect
- **api**: add item models and browsing queries
- **api**: add played, favorite and image requests
- **api**: add playback info, stream sources and reports
- **api**: expose the server id on sessions
- **api**: expose the authorization header on sessions
- **player**: create a headless mpv instance behind the mpv feature
- **player**: add media source, track and event types
- **player**: load media and report playback lifecycle events
- **player**: add pause, seek, volume and position events
- **player**: list and select audio and subtitle tracks
- **player**: render video through the mpv opengl api
- **core**: add the core dependencies and error type
- **player**: add playback speed
- **core**: persist the device id and saved session
- **core**: store the access token in the keyring with a file fallback
- **core**: sign in, restore and sign out
- **core**: drive the Quick Connect flow
- **core**: add the domain models
- **core**: add the catalog service
- **core**: cache item images in memory and on disk
- **core**: map Jellyfin streams to mpv tracks
- **core**: add the playback controller
- **core**: handle the end of playback and the next episode
- **core**: flush the last progress report on shutdown
- **core**: give series details their next episode
- **core**: bound the image disk cache
- **api**: recognize video items
- **core**: show mixed and home video libraries
- **ui**: open the application window
- **ui**: add the theme, the Inter font and the base components
- **core**: play the next episode to watch of a series
- **ui**: add the application state machine
- **ui**: convert core models and errors for display
- **ui**: sign in with a password or Quick Connect
- **ui**: show the home screen
- **ui**: play video under the interface
- **ui**: add the player controls
- **ui**: add settings, sign out and session expiry
- **ui**: say so when the home screen has nothing to show
- **api**: restrict an item query to a list of ids
- **core**: browse and list genres across all libraries
- **core**: filter listings by watch state, including in progress
- **core**: expose community and official ratings on details
- **core**: remember the server name with the session
- **ui**: show the server name in the settings
- **ui**: navigate with a stack of screens
- **ui**: add the poster grid and dropdown components
- **ui**: browse movies, shows and favorites
- **ui**: search movies and shows
- **ui**: show movie details and open them from every screen
- **ui**: show series details with seasons and episodes
- **ui**: bundle translations and add French
- **ui**: read a window size and memory-only tokens from the env
- **ui**: read a scale factor from the environment
- **ui**: advertise the application id to the compositor
- **nix**: package the app in the flake
- **ui**: show playback to the desktop over mpris on linux
- **api**: fetch the media segments of an item
- **core**: offer the skippable segment at the playback position
- **ui**: offer to skip intros, recaps and credits in the player
- **player**: set how plain-text subtitles look
- **core**: save the subtitle style and apply it to the player
- **ui**: pick the subtitle style in the settings
- **api**: read trickplay info and fetch tile sheets
- **core**: pick trickplay thumbnails and cache their sheets
- **ui**: preview the seek bar time with its trickplay thumbnail
- **api**: ask playback info with a device profile and a bitrate limit
- **core**: play a server transcode under a quality limit
- **core**: remember the chosen streaming quality
- **ui**: offer a streaming quality in the player settings menu
- **ui**: add subtitle and audio delays to the player
- **ui**: add a fullscreen launch option
- **ui**: keep the screen awake during playback on linux
- **api**: read item chapters
- **ui**: show chapters on the seek bar and in a menu
- **ui**: show playback statistics with the I key
- **ui**: add next episode and segment skipping options
- **core**: remember audio and subtitle choices per series
- **ui**: add more like this to detail pages
- **ui**: add cast and crew pages
- **ui**: add collection pages
- **api**: let item listings leave images and user data out
- **ui**: show detail pages as they were left on back
- **api**: find jellyfin servers with udp discovery
- **core**: discover servers and read their version
- **ui**: list jellyfin servers found on the local network
- **ui**: authorize another device with a quick connect code
- **ui**: share what is playing on discord when enabled
- **ui**: search and download subtitles from the player
- **ui**: print the version with --version
- **ui**: show what to resume in the home banner
- **ui**: scroll rows with arrows, the wheel and the keyboard
- **ui**: show details when hovering a poster
- **api**: hide an item from continue watching
- **core**: describe what a context menu acts on
- **ui**: open a context menu on movies, series and episodes
- **ui**: show skeletons while pages load
- **ui**: open playback statistics from the player bar
- **ui**: pause with a click on the video
- **ui**: show the time remaining
- **core**: remember the volume
- **ui**: change the volume with the wheel over the video
- **ui**: list keyboard shortcuts with the ? key
- **core**: measure and clear the image cache
- **ui**: add a diagnostics section to settings
- **ui**: undo taking an item out of continue watching
- **player**: report the libmpv version
- **ui**: scroll the cast row with arrows, the wheel and the keyboard
- **ui**: show a crossed-out speaker while muted
- **core**: keep the last answers of the server
- **ui**: show the last answer of a page while it is asked for anew
- **ui**: load what is likely to be opened next in the background
- **api**: ask the server to convert a file it would play as is
- **core**: convert a file that cannot be played, retry a failed item
- **api**: read the bitrate of a media source
- **core**: show a spinner while the stream waits, offer a lower quality
- **ui**: replace the logo with the bubble mark
- **core**: remember the interface language
- **ui**: choose the interface language in settings

### Bug fixes

- **api**: send genres pipe delimited
- **player**: take a borrowed display and reset vid on load
- **player**: describe mpv errors in readable text
- **player**: report the position when playback ends
- **player**: do not join the event thread when dropped from it
- **player**: refresh video exactly when a renderer comes back
- **player**: exit the example when playback fails
- **player**: make the video refresh seek best effort
- **player**: document how stream indexes map to Jellyfin
- **core**: keep the token stores consistent
- **core**: treat keyring errors as a missing token on load
- **core**: tighten session clean-up
- **core**: keep the config unchanged when saving fails
- **core**: keep episodes without a series name and add image fallbacks
- **player**: report the position before the seek ends
- **core**: isolate items and send reports from their own task
- **core**: pass global player state and report expiry once
- **core**: keep reporting after a seek back from the end
- **core**: ignore track lists from before the default selection
- **core**: unpause each new item on load
- **core**: move a corrupt token file aside
- **core**: refetch an image whose cache file is empty
- **core**: map a 401 on Quick Connect initiate to disabled
- **core**: keep handling commands while an item loads
- **core**: never load an item once shutdown is requested
- **core**: list only movie and show libraries
- **core**: offer only tracks the player knows
- **repo**: make the test server script wait longer and find ffmpeg
- **repo**: validate the scan timeout and clean up on failure
- **player**: report track selection changes mpv would coalesce
- **core**: run the first image trim on get outside a runtime
- **core**: clear the image trim flag when its task is cancelled
- **core**: apply Previous and Next sent while an item loads
- **core**: include videos in favorites
- **ui**: dim disabled nav items and name every message explicitly
- **ui**: fetch a covering banner image and use the design row title
- **ui**: keep the live generation and wait on exit after a hide error
- **ui**: keep the video backdrop and release players off the UI thread
- **ui**: keep the player shortcuts after a control disappears
- **core**: forget the session before logging out
- **ui**: create the player off the UI thread
- **ui**: tell the user when video cannot be shown
- **ui**: keep empty text fields one line tall
- **repo**: scan the test libraries once both exist
- **ui**: center the volume slider on the player bar
- **ui**: trigger buttons and cards on the first click
- **core**: expire only the session that was rejected
- **ui**: expire the session when an image is rejected
- **ui**: refresh the origin screen when playback stops late
- **ui**: recover from library loading failures
- **ui**: keep searching while the text changes
- **ui**: clear the search loading state when nothing is sent
- **ui**: hide more info when the banner item has no detail page
- **ui**: keep the series page consistent while it reloads
- **ui**: wrap the detail page actions on narrow windows
- **ui**: translate the forced track detail in the singular
- **ui**: refresh search results after playback
- **ui**: refresh every stacked screen when playback ends by itself
- **ui**: keep loaded thumbnails across reloads
- **ui**: start playback only from the screen that asked for it
- **ui**: go back with the mouse button from the settings
- **ui**: reload the screens below a detail after a change
- **ui**: honor LC_ALL=C as English
- **ui**: keep the detail header readable on bright backdrops
- **ui**: keep the settings sections at their natural height
- **ui**: keep search results right below the search field
- **nix**: drop x86_64-darwin, which nixpkgs no longer supports
- **api**: give each live test sign-in its own device id
- **ui**: sign in once the server check ends when clicked during it
- **ui**: say when the sign-in token is only kept in memory
- **core**: give the playing item artwork that exists
- **ui**: spread poster grid columns up to the right margin
- **ui**: show the position after a seek made while paused
- **core**: count trickplay thumbnails from the run time
- **ui**: keep the player controls up while the pointer is on them
- **api**: limit the transcode height to the chosen quality
- **ui**: underline no tab on the settings page
- **ui**: fit track details in the player menus
- **core**: load server subtitle files without holding a transcode
- **ui**: ask for fullscreen again once the window is shown
- **core**: add up delay steps sent before their event
- **ui**: release a screen inhibition granted after its timeout
- **repo**: let the flatpak reach the screen saver service
- **ui**: match the chapter mockups and fix chapter jumps
- **ui**: leave the total bitrate out until each stream has one
- **player**: word hdr tone mapping as in the design
- **ui**: accept shift x for the subtitle delay too
- **ui**: ask for statistics as soon as a new item is ready
- **ui**: keep the screen awake through loads and the countdown
- **ui**: stop asking for a screen inhibition after a failure
- **ui**: word hdr and transcode reasons in the user's language
- **ui**: let escape and f11 leave only the player's own fullscreen
- **player**: report hdr as tone mapped with the render api
- **ui**: keep the french skip choices inside the settings column
- **ui**: keep the skip notice timer stopped while no notice shows
- **core**: keep the track memory on picks without a language
- **core**: keep track choices apart for each account
- **core**: keep a queued next or previous across a track request
- **core**: name the media source when asking for other streams
- **core**: ask a transcode for the subtitle remembered for its series
- **core**: leave a segment the user seeks into to them
- **core**: hold the next episode countdown while paused
- **ui**: fill the countdown line by the time the next episode starts
- **ui**: hide the skip notice while a player menu is open
- **core**: keep auto-skip after the skip button
- **core**: keep the director of a long cast in one card per person
- **core**: keep the box sets whose items list fine
- **core**: list favorite box sets in favorites
- **ui**: keep the favorite button on the line of the detail buttons
- **ui**: play only the movies of a collection
- **ui**: name series on person pages and write the 1st in french
- **ui**: finish loading a series page restored on back
- **ui**: scroll the sign-in card when the window is too short
- **api**: bound discovery answers and ask versions anonymously
- **ui**: list found servers before their version is known
- **ui**: keep only the digits of a quick connect code
- **repo**: grant every discord ipc socket to the flatpak
- **api**: read a null user policy as no permission
- **core**: tell subtitle files without a path apart
- **ui**: show the discord activity again after discord restarts
- **ui**: look for discord only in the runtime dir when there is one
- **core**: answer a subtitle reload across a reload of the item
- **core**: replace a subtitle downloaded again in the same language
- **api**: request the overview of listed episodes
- **ui**: align episode durations at the end of the row
- **ui**: keep the volume next to the player buttons
- **ui**: cut episode overviews after two lines
- **ui**: make the top bar solid once the page scrolls under it
- **ui**: give the top bar room under the window edge
- **ui**: keep the pointer from cards under the top bar
- **ui**: leave the filters out of the person bones
- **player**: make the seek preview follow the pointer
- **ui**: never pause on a slow double click
- **ui**: keep the keyboard working around the context menu
- **ui**: show the context menu before its rows are known
- **ui**: keep every loaded page when an item changes
- **ui**: go back with the mouse back button over the top bar
- **ui**: polish rows, the hover card and the context menu
- **ui**: keep skipping beside the playback statistics
- **ui**: keep the playback statistics under the top bar
- **ui**: pause at once on a click on the video
- **ui**: keep writing the log file when a rotation fails
- **ui**: redact whole quoted values in the log file
- **ui**: keep the log file private and other crates at debug
- **ui**: fit copied logs in a bug report
- **ui**: say when the logs could not be copied
- **ui**: keep the diagnostics buttons whole in french
- **ui**: save the volume once it rests
- **ui**: dim previous search results while new ones load
- **ui**: show episode bones right after the header bones
- **ui**: keep a double click when a skip button appears
- **ui**: keep the toast on screen beside the statistics
- **ui**: keep the logs row still once they are copied
- **ui**: never scroll by dragging with the mouse
- **ui**: draw names the bitmap fonts left blank
- **ui**: hide every server from copied logs without blocking
- **ui**: draw player icons without an extra texture
- **ui**: give the focus back only to the element that had it
- **ui**: keep what a menu changed and the season it asked for
- **ui**: keep playing on a double click on a chosen option
- **ui**: match the mockup of the home banner
- **api**: play the file as is at the original quality
- **core**: tell when the server answered a stop report
- **ui**: load the next page while a new answer waits for the pointer
- **ui**: hide more forms of a server address in the copied log
- **ui**: bound the wait for the fallback fonts before the window shows
- **ui**: keep the focus of a menu row through every rebuild
- **ui**: reach a season that the last answer for a series lacks
- **ui**: keep the stats panel still under a stacked skip notice
- **ui**: go back with the mouse over everything a page shows
- **ui**: word every duration the same way
- **ui**: draw every icon in the color of its file
- **player**: tell a failed audio or video output from a bad file
- **core**: keep the pages of the next launch apart from the others
- **ui**: reload only the screen shown when a stop is reported
- **ui**: keep a loaded page when it is asked for again in the background
- **core**: write the last pages outside the lock of the answers
- **core**: account for the saved pages and the whole home
- **ui**: reload the screen the player reveals once, on the settled stop
- **ui**: let go of the pointed card when another page shows
- **core**: convert a file only when the server can serve it
- **ui**: drop the offer of a lower quality on a new item or a choice
- **core**: sweep the pages left by every process on removal
- **ui**: hide only the address last typed at the sign-in in copied logs
- **ui**: keep a source line named like a short server in copied logs
- **core**: settle a stop whose report the session refused
- **deps**: update url for RUSTSEC-2026-0592
- **api**: list only videos to resume

### Performance

- **core**: trim the image disk cache only when over budget
- **ui**: decode trickplay sheets faster and keep four
- **core**: download at most six images at a time
- **core**: download the images of the page shown first, 16 at a time
