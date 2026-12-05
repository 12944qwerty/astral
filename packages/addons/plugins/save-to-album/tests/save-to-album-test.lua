local values = {}
local handler = nil
astral = {
	MediaKind = { Image = "image", Video = "video" },
	i18n = { t = |key| -> key },
	settings = {
		text = function() end,
		get = function(key, fallback)
			if values[key] == nil then
				return fallback
			end
			return values[key]
		end,
	},
	media = {
		on_save = function(fn)
			handler = fn
		end,
	},
}
dofile(arg[1])

local function saved()
	local replied = {}
	handler({ url = "https://cdn.discordapp.com/a.png", kind = astral.MediaKind.Image }, function(url, options)
		replied = { url = url, album = options and options.album }
	end)
	return replied
end

local default = saved()
assert(default.url == nil)
assert(default.album == "Discord")

values.album = "  Memes  "
assert(saved().album == "Memes")

values.album = "   "
assert(saved().album == "Discord")
print("save-to-album ok")
