local handler, opened, requests = nil, {}, {}
local values = {}
astral = {
	log = function() end,
	i18n = {
		t = function(key)
			return key
		end,
	},
	settings = {
		values = values,
		option = function(value, title)
			return { value = value, title = title }
		end,
		choice = function(key, _, _, default)
			values[key] = default
		end,
	},
	net = {
		request = function(options, callback)
			requests[#requests + 1] = { url = options.url, callback = callback }
		end,
	},
	ui = {
		open = function(url)
			opened[#opened + 1] = url
		end,
	},
	events = {
		on = function(_, fn)
			handler = fn
		end,
	},
	Event = { LinkOpen = "link.open" },
}
dofile(arg[1])

assert(handler({ url = "https://example.com/x" }) == false)
assert(handler({ url = "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT?si=1" }) == false)

values.service = "appleMusic"
assert(handler({ url = "https://open.spotify.com/intl-de/track/4cOdK2wGLETKBW3PvgPWqT" }) == true)
assert(requests[1].url == "https://open.spotify.com/intl-de/track/4cOdK2wGLETKBW3PvgPWqT")
requests[1].callback({
	status = 200,
	body = '<meta property="og:title" content="Never Gonna Give You Up"/>'
		.. '<meta property="og:description" content="Rick Astley · Song · 1987"/>',
})
assert(opened[1] == "https://music.apple.com/search?term=Rick%20Astley%20Never%20Gonna%20Give%20You%20Up")

values.service = "spotify"
assert(handler({ url = "https://music.apple.com/us/album/whenever-you-need-somebody/1559523357?i=1559523359" }))
assert(requests[2].url == "https://itunes.apple.com/lookup?id=1559523359&country=us")
requests[2].callback({
	status = 200,
	json = { results = { { artistName = "Rick Astley", trackName = "Together Forever" } } },
})
assert(opened[2] == "https://open.spotify.com/search/Rick%20Astley%20Together%20Forever")

assert(handler({ url = "https://music.youtube.com/watch?v=dQw4w9WgXcQ&feature=share" }))
assert(
	requests[3].url
		== "https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fmusic.youtube.com%2Fwatch%3Fv%3DdQw4w9WgXcQ"
)
local topic = { title = "Never Gonna Give You Up", author_name = "Rick Astley - Topic" }
requests[3].callback({ status = 200, json = topic })
assert(opened[3] == "https://open.spotify.com/search/Rick%20Astley%20Never%20Gonna%20Give%20You%20Up")

assert(handler({ url = "https://www.deezer.com/en/track/781592622" }))
assert(requests[4].url == "https://api.deezer.com/track/781592622")
requests[4].callback({ status = 404 })
assert(opened[4] == "https://www.deezer.com/en/track/781592622")
print("song-link-converter ok")
