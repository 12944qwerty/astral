local rewrites = {}
local values = {}
local changes = {}
local overrides = {}
local refreshed = 0
local function key(path)
	return table.concat(path, ".")
end
astral = {
	log = function() end,
	i18n = {
		t = function(text)
			return text
		end,
	},
	settings = {
		values = values,
		switch = function(name, _, default)
			values[name] = default
		end,
		on_change = function(name, fn)
			changes[name] = fn
		end,
	},
	ui = {
		image_rewrite = function(prefix, fn)
			rewrites[prefix] = fn
		end,
		refresh = function()
			refreshed = refreshed + 1
		end,
	},
	discord = {
		override_setting = function(path, value)
			overrides[key(path)] = value
		end,
		clear_setting = function(path)
			overrides[key(path)] = nil
		end,
		guild = function(id)
			return id == "9" and { id = id } or nil
		end,
		emoji = function(id)
			if id == "5" then
				return { id = id, name = "wave", animated = true }
			end
			if id == "6" then
				return { id = id, name = "github", animated = false }
			end
			return nil
		end,
	},
}
dofile(arg[1])
local cdn = rewrites["https://cdn.discordapp.com/"]
local media = rewrites["https://media.discordapp.net/"]
local avatars = cdn
assert(
	avatars("https://cdn.discordapp.com/avatars/1/a_abc123.webp?size=44")
		== "https://cdn.discordapp.com/avatars/1/a_abc123.webp?size=44&animated=true"
)
assert(avatars("https://cdn.discordapp.com/avatars/1/abc123.webp?size=44") == nil)
local emojis = cdn
assert(emojis("https://cdn.discordapp.com/emojis/5.webp") == "https://cdn.discordapp.com/emojis/5.webp?animated=true")
assert(emojis("https://cdn.discordapp.com/emojis/5.webp?animated=true") == nil)
assert(emojis("https://cdn.discordapp.com/emojis/6.webp?size=48") == nil)
assert(emojis("https://cdn.discordapp.com/emojis/7.webp?size=48") == nil)
local collectibles = cdn
assert(
	collectibles("https://cdn.discordapp.com/media/v1/collectibles-shop/123/static")
		== "https://cdn.discordapp.com/media/v1/collectibles-shop/123/animated?animated=true"
)
assert(collectibles("https://cdn.discordapp.com/media/v1/collectibles-shop/123/animated?animated=true") == nil)
assert(overrides["6.14.1"] == true and overrides["6.15.1"] == 0 and overrides["6.11.1"] == true)
local decorations = cdn
assert(
	decorations("https://cdn.discordapp.com/avatar-decoration-presets/a_1.png?size=96&passthrough=false")
		== "https://cdn.discordapp.com/avatar-decoration-presets/a_1.png?size=96&passthrough=true"
)
assert(decorations("https://cdn.discordapp.com/avatar-decoration-presets/1.png?size=96") == nil)
local stickers = media
assert(
	stickers("https://media.discordapp.net/stickers/4.png?size=160&passthrough=false")
		== "https://media.discordapp.net/stickers/4.png?size=160&passthrough=true"
)
assert(stickers("https://media.discordapp.net/stickers/4.webp?size=160&quality=lossless") == nil)
local banners = cdn
assert(
	banners("https://cdn.discordapp.com/banners/9/a_f.png")
		== "https://cdn.discordapp.com/banners/9/a_f.png?animated=true"
)
values.servers = false
assert(banners("https://cdn.discordapp.com/banners/9/a_f.png") == nil)
assert(
	banners("https://cdn.discordapp.com/banners/8/a_f.png")
		== "https://cdn.discordapp.com/banners/8/a_f.png?animated=true"
)
values.avatars = false
assert(avatars("https://cdn.discordapp.com/avatars/1/a_abc123.webp?size=44") == nil)
values.gifs = false
changes.gifs()
assert(overrides["6.11.1"] == nil and overrides["6.14.1"] == true and refreshed == 1)
print("always-animate ok")
