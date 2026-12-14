# External APIs

Phenakistiscope enriches the library with metadata from public APIs: TMDB for films and series, MusicBrainz and the Cover Art Archive for music. Each one has terms of use. This page records what they require and how the app follows them. Read it before changing any code that calls them.

| Service | Used for | Key | Attribution | Main limits |
| --- | --- | --- | --- | --- |
| [TMDB](https://www.themoviedb.org) | Films, series, seasons and episodes: posters, backdrops, summaries, cast, genres, durations | A personal API token | Required: TMDB logo and notice | No commercial use. Nothing cached for more than 6 months |
| [MusicBrainz](https://musicbrainz.org) | Artists, albums and tracks | None | Not required, given anyway | 1 request per second. A User-Agent that identifies the app |
| [Cover Art Archive](https://coverartarchive.org) | Album covers | None | Given with MusicBrainz | Same User-Agent |

The terms were last checked on 2026-12-14. Links: [TMDB API terms of use](https://www.themoviedb.org/api-terms-of-use), [TMDB logos and attribution](https://www.themoviedb.org/about/logos-attribution), [MusicBrainz rate limiting](https://musicbrainz.org/doc/MusicBrainz_API/Rate_Limiting), [MusicBrainz data license](https://musicbrainz.org/doc/About/Data_License), [Cover Art Archive API](https://musicbrainz.org/doc/Cover_Art_Archive/API).

## TMDB

### Getting a token

Each developer uses their own token. It is free for non-commercial use.

1. Create an account on [themoviedb.org](https://www.themoviedb.org/signup).
2. In **Settings, API**, request a key of type **Developer**, which is the non-commercial one. Describe the app as a free, open-source media center.
3. Copy the **API Read Access Token**, the long one, not the short "API Key".
4. Copy [`.env.example`](../../.env.example) to `.env` at the root of the repository, and paste the token after `TMDB_API_TOKEN=`.

The token is a secret: it never goes in the repository, in a commit, in an issue or in a CI log. `.env` is in `.gitignore`. The tests never call TMDB (see [Tests](#tests)), so CI needs no token.

The token is sent as a bearer token, in the `Authorization: Bearer <token>` header, never in the URL, so it doesn't end up in logs.

Without a token, the library still works: films and series keep the title read from their file name, with no poster or summary.

### What the terms require, and what we do

| The terms say | What Phenakistiscope does |
| --- | --- |
| No commercial use without a written agreement with TMDB | Phenakistiscope is free software, with no ads and no paid features. Its key is a Developer key |
| Show the TMDB logo, less prominent than the app's own logo, without implying that TMDB endorses the app | The About screens must show TMDB's logo, smaller than ours, next to the notice below |
| Show this notice prominently: "This product uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB." | The notice must be shown word for word, see [Where the attribution appears](#where-the-attribution-appears) |
| Don't cache any information from TMDB for more than 6 months | Metadata is refreshed after 30 days when the network is available. TMDB data older than 6 months that can't be refreshed is deleted, and the item falls back to its file name |
| Don't use an excessive amount of bandwidth | Each item is fetched once, then refreshed at most every 30 days. Images are fetched at the size the TV needs (`w500` posters, `w1280` backdrops), never the original, and kept in the local cache |
| Don't hide the identity of the app | Requests send the same User-Agent as for MusicBrainz, below |
| Don't use TMDB content with a machine learning or AI application | Phenakistiscope uses no machine learning |

TMDB's brand colors and logos are on its [logos page](https://www.themoviedb.org/about/logos-attribution). Use one of those logos as it is: don't redraw it, recolor it or change its proportions.

## MusicBrainz

MusicBrainz needs no key, but it asks every application to identify itself and to keep a low request rate.

| The rules say | What Phenakistiscope does |
| --- | --- |
| Every request sends a User-Agent with the application's name, its version, and a way to contact its maintainers | Every request sends `Phenakistiscope/<version> ( https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49 )`. The contact is the repository, not a personal email address |
| At most 1 request per second on average, from each IP address. Above that, every request is refused with HTTP 503 | The client waits at least one second between two requests. On a 503, it stops and tries again at the next enrichment, never in a loop |
| Don't poll for changes, and don't wake up at a fixed time of day to make requests | An album is fetched once, when it is added. It is fetched again only when the user asks for it |

The core data of MusicBrainz (artists, releases, recordings) is in the public domain, under [CC0](https://creativecommons.org/publicdomain/zero/1.0/): no attribution is required. We credit MusicBrainz anyway, next to TMDB.

## Cover Art Archive

Album covers come from the Cover Art Archive, run with MusicBrainz and hosted by the Internet Archive.

- The app asks for `https://coverartarchive.org/release/<release id>/front-500`, which redirects to a 500-pixel image. That is enough for the TV, and smaller than the original.
- Requests send the same User-Agent as for MusicBrainz.
- The images belong to their rights holders. The app shows them as the cover of the matching album, and keeps them in its local cache. It never publishes them anywhere else.

## Where the attribution appears

Each of these places must show the attribution. Whoever builds one of them adds it.

| Where | What it shows |
| --- | --- |
| TV app, About screen | The TMDB logo and its notice, then "Music data from MusicBrainz. Album covers from the Cover Art Archive." |
| Phone remote, About page | The same |
| User guide | The same text, on the page that explains where metadata comes from |

## Tests

The tests never call these APIs. They read recorded responses, stored as files next to the tests, through a fake HTTP client. This is what the brief requires: the tests pass without a network connection, and without a token.

To record a new response, call the API by hand with your own token, and save the JSON body. Remove anything personal from it first.
