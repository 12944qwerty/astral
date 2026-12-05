package.path = arg[1]:gsub("main.lua$", "?.lua;") .. package.path
local gateway = nil
local intercept = nil
local dispatched = {}
local requests = {}
local pages = {
	["https://itunes.apple.com/lookup?id=617154366&entity=song&country=us"] = '{"results":[{"wrapperType":"track","trackName":"Get Lucky","artistName":"Daft Punk","previewUrl":"https://audio-ssl.itunes.apple.com/get-lucky.m4a"}]}',
	["https://api.deezer.com/track/67238735"] = '{"title":"Get Lucky","artist":{"name":"Daft Punk"},"preview":"https://cdnt-preview.dzcdn.net/get-lucky.mp3"}',
	["https://open.spotify.com/embed/track/2Foc5Q5nqNiosCNqttzHof"] = '<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Get Lucky","artists":[{"name":"Daft Punk"}]}}}}}}</script>',
	["https://itunes.apple.com/search?term=Get%20Lucky%20Daft%20Punk&media=music&entity=song&limit=10"] = '{"results":[{"trackName":"Lucky Star","artistName":"Madonna","previewUrl":"https://audio-ssl.itunes.apple.com/lucky-star.m4a"},{"trackName":"Get Lucky","artistName":"Daft Punk","previewUrl":"https://audio-ssl.itunes.apple.com/get-lucky.m4a"}]}',
}
astral = {
	Event = { Gateway = "gateway" },
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	net = {
		intercept = function(spec)
			intercept = spec
		end,
		request = function(spec, fn)
			requests[#requests + 1] = spec.url
			if spec.method == "HEAD" then
				fn({ status = 200, headers = { ["content-length"] = "1024" } })
				return
			end
			local body = pages[spec.url]
			fn(body and { status = 200, body = body } or { status = 404 })
		end,
	},
	gateway = {
		dispatch = function(kind, data)
			dispatched[#dispatched + 1] = { kind = kind, data = data }
		end,
	},
	i18n = { t = |key| -> key == "PREVIEW" and "Preview" or key },
	json = require("pluto:json"),
}
dofile(arg[1])

local links = require("lib.links")
local sources = require("lib.sources")

local spotify = links.parse("https://open.spotify.com/intl-de/track/2Foc5Q5nqNiosCNqttzHof?si=abc")
assert(spotify.service == "spotify" and spotify.kind == "track" and spotify.id == "2Foc5Q5nqNiosCNqttzHof")
assert(links.parse("https://open.spotify.com/track/short") == nil)
local apple = links.parse("https://music.apple.com/us/album/get-lucky/617154241?i=617154366")
assert(apple.service == "apple" and apple.kind == "song" and apple.id == "617154366" and apple.country == "us")
assert(links.parse("https://music.apple.com/gb/album/random-access-memories/617154241").id == "617154241")
assert(links.parse("https://www.deezer.com/fr/track/67238735").id == "67238735")
assert(links.parse("https://tidal.com/browse/track/77646169").service == "tidal")
assert(links.parse("https://example.com/track/1") == nil)
local found = links.in_message({ content = "a https://www.deezer.com/track/67238735 b", embeds = { { url = "https://www.deezer.com/track/67238735" }, { url = "https://tidal.com/track/1" } } })
assert(#found == 2 and found[1].href == "https://www.deezer.com/track/67238735")

assert(sources.clip_type("https://p.scdn.co/mp3-preview/x") == "audio/mpeg")
assert(sources.clip_type("https://audio-ssl.itunes.apple.com/x.m4a") == "audio/mp4")
assert(sources.tidal_collection('<meta property="og:title" content="Daft Punk - Get Lucky &amp; More">').title == "Get Lucky & More")
assert(sources.tidal_collection('<meta property="og:title" content="TIDAL">') == nil)
local album = sources.deezer_collection({ title = "RAM", artist = { name = "Daft Punk" }, tracks = { data = { { title = "Give Life Back to Music" }, { title = "Get Lucky", preview = "https://cdnt-preview.dzcdn.net/x.mp3" } } } })
assert(#album.tracks == 2 and album.tracks[1].search == "Give Life Back to Music" and album.tracks[2].preview)

local created = { id = "1000", channel_id = "20", content = "listen https://music.apple.com/us/album/get-lucky/617154241?i=617154366", attachments = {} }
assert(gateway({ type = "MESSAGE_CREATE", data = created }) == created)
local clip = created.attachments[1]
assert(clip.id == "999" and clip.filename == "Get Lucky.m4a" and clip.content_type == "audio/mp4" and clip.size == 1024)
assert(clip.url == "https://audio-ssl.itunes.apple.com/get-lucky.m4a" and clip.description == "Preview")

local deezer = { id = "2000", channel_id = "20", content = "https://www.deezer.com/track/67238735", attachments = { { id = "5", filename = "a.png" } } }
gateway({ type = "MESSAGE_CREATE", data = deezer })
assert(#deezer.attachments == 2 and deezer.attachments[2].filename == "Get Lucky.mp3" and deezer.attachments[2].content_type == "audio/mpeg")

local unfurled = { id = "2000", channel_id = "20", content = "https://www.deezer.com/track/67238735", attachments = { { id = "5", filename = "a.png" }, { id = "1999", filename = "Get Lucky.mp3" } }, embeds = {} }
gateway({ type = "MESSAGE_UPDATE", data = unfurled })
assert(#unfurled.attachments == 2 and unfurled.attachments[1].id == "5" and unfurled.attachments[2].id == "1999")

local spotify_message = { id = "3000", channel_id = "20", content = "https://open.spotify.com/track/2Foc5Q5nqNiosCNqttzHof", attachments = {} }
gateway({ type = "MESSAGE_CREATE", data = spotify_message })
assert(spotify_message.attachments[1].url == "https://audio-ssl.itunes.apple.com/get-lucky.m4a")

local plain = { id = "4000", channel_id = "20", content = "no music here", attachments = {} }
assert(gateway({ type = "MESSAGE_CREATE", data = plain }) == nil and #plain.attachments == 0)

local response = intercept.response({ path = "/api/v9/channels/20/messages" }, { status = 200, body = '[{"id":"1000","content":"https://music.apple.com/us/album/get-lucky/617154241?i=617154366","attachments":[]}]' })
assert(response and response.body:find("Get Lucky.m4a", 1, true) and response.body:find('"channel_id":"20"', 1, true))
assert(intercept.response({ path = "/api/v9/channels/20/messages" }, { status = 500, body = "" }) == nil)

astral.on_stop()
local restored = 0
for _, event in ipairs(dispatched) do
	if event.kind == "MESSAGE_UPDATE" and event.data.id == "2000" then
		restored += 1
		assert(#event.data.attachments == 1 and event.data.attachments[1].id == "5")
	end
end
assert(restored == 1)

print("music-previews ok")
