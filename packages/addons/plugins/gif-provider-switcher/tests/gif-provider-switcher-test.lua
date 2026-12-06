local intercepts, network, responded = {}, {}, nil
local values = {}
astral = {
	i18n = {
		t = function(key)
			local strings = {}
			return strings[key] or key
		end,
	},
	log = function() end,
	settings = {
		get = |key, fallback| -> values[key] or fallback,
		option = |value| -> value,
		section = function()
			return { choice = function() end }
		end,
	},
	json = {
		array = || -> {},
		encode = |value| -> value,
		decode = || -> nil,
	},
	Color = {},
	InsertNodeType = {},
	Align = {},
	Justify = {},
	ui = {
		insert = function() end,
		node = function() end,
		refresh = function() end,
	},
	net = {
		HOLD = "hold",
		intercept = function(definition)
			intercepts[definition.path] = definition
		end,
		request = function(options, fn)
			network = { url = options.url, callback = fn }
		end,
		respond = function(id, response)
			responded = { id = id, response = response }
		end,
		release = function() end,
	},
}
dofile(arg[1])
local search = intercepts["^/api/v%d+/gifs/search$"]
assert(
	search.request({ id = "1", url = "https://discord.com/api/v9/gifs/search?q=happy+cat&media_format=mp4" }) == "hold"
)
assert(network.url:find("api.tenor.com", 1, true) and network.url:find("q=happy%20cat", 1, true))
network.callback({
	status = 200,
	json = {
		results = {
			{
				id = "t1",
				itemurl = "https://tenor.com/t1",
				media = { { gif = { url = "https://g/1.gif" }, tinymp4 = { url = "https://g/1.mp4", dims = { 10, 20 } } } },
			},
		},
	},
})
assert(
	responded.id == "1"
		and responded.response.body[1].src == "https://g/1.mp4"
		and responded.response.body[1].width == 10
)
local suggest = intercepts["^/api/v%d+/gifs/suggest$"]
assert(suggest.request({ id = "3", url = "https://discord.com/api/v9/gifs/suggest?q=ca&locale=en-US" }) == "hold")
assert(network.url:find("search_suggestions", 1, true) and network.url:find("locale=en_US", 1, true))
network.callback({ status = 200, json = { results = { "cats", "cat love" } } })
assert(responded.id == "3" and responded.response.body[2] == "cat love")
local trending = intercepts["^/api/v%d+/gifs/trending$"]
assert(trending.request({ id = "4", url = "https://discord.com/api/v9/gifs/trending?locale=en-US" }) == "hold")
assert(network.url:find("categories", 1, true))
network.callback({ status = 200, json = { tags = { { searchterm = "sleepy", image = "https://t/s.gif" } } } })
assert(responded.response.body.categories[1].name == "sleepy" and responded.response.body.gifs[1].src == "https://t/s.gif")
network = nil
assert(trending.request({ id = "5", url = "https://discord.com/api/v9/gifs/trending" }) == "hold")
assert(network == nil and responded.id == "5")
local integration = intercepts["^/api/v%d+/integrations/[^/]+/search$"]
assert(integration.request({ id = "6", url = "https://discord.com/api/v9/integrations/tenor/search?query=dog" }) == "hold")
assert(network.url:find("q=dog", 1, true))
values.provider = "giphy"
assert(search.request({ id = "7", url = "https://discord.com/api/v9/gifs/search?q=x&media_format=tinywebp" }) == "hold")
network.callback({
	status = 200,
	json = {
		data = {
			{
				id = "g1",
				url = "https://giphy.com/g1",
				images = { original = { url = "https://g/o.gif" }, fixed_height = { webp = "https://g/f.webp", width = "200", height = "100" } },
			},
		},
	},
})
assert(responded.response.body[1].src == "https://g/f.webp" and responded.response.body[1].width == 200)
values.provider = "discord"
assert(search.request({ id = "2", url = "https://discord.com/api/v9/gifs/search?q=x" }) == nil)
print("gif-provider-switcher ok")
