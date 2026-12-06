local t = astral.i18n.t
local TENOR_KEY = "3Z0688EVWYKH"
local GIPHY_KEY = "Gc7131jiJuvI7IdN0HZ1D7nh0ow5BU6g"
local LIMIT = 40
local SUGGESTION_LIMIT = 5
local PROVIDERS = { "tenor", "giphy", "discord" }
local PROVIDER_NAMES = { tenor = "PROVIDER_TENOR", giphy = "PROVIDER_GIPHY", discord = "PROVIDER_KLIPY" }
local BUTTON_ACTION = "provider"
local ICON_SIZE = 20
local ICON_COLOR = 0xFFB5BAC1
local categories_cache = {}

local settings = astral.settings.section(t("PROVIDER"))
settings:choice("provider", t("PROVIDER"), {
	astral.settings.option("tenor", t("PROVIDER_TENOR"), t("PROVIDER_TENOR_SUBTITLE")),
	astral.settings.option("giphy", t("PROVIDER_GIPHY"), t("PROVIDER_GIPHY_SUBTITLE")),
	astral.settings.option("discord", t("PROVIDER_KLIPY"), t("PROVIDER_KLIPY_SUBTITLE")),
}, "tenor")

local function encode(text)
	return (
		tostring(text or ""):gsub("[^%w%-_%.~]", |character| -> string.format("%%%02X", character:byte()))
	)
end

local function query_of(url, key)
	local value = url:match($"[?&]{key}=([^&]*)")
	return value and value:gsub("+", " "):gsub("%%(%x%x)", |hex| -> string.char(tonumber(hex, 16))) or nil
end

local function media_format(request)
	return query_of(request.url, "media_format") or "mp4"
end

local function tenor_format(format)
	if format:find("webp", 1, true) then
		return "webp"
	end
	return format:find("webm", 1, true) and "tinywebm" or "tinymp4"
end

local function giphy_format(format)
	return format:find("webp", 1, true) and "webp" or "mp4"
end

local function tenor_gif(item, format)
	local media = type(item.media) == "table" and item.media[1] or nil
	local gif = media and media.gif
	local rendition = media and media[tenor_format(format)]
	if not gif or not gif.url or not rendition or not rendition.url or not item.itemurl then
		return nil
	end
	return {
		id = item.id,
		title = item.title or item.h1_title or "",
		url = item.itemurl,
		gif_src = gif.url,
		src = rendition.url,
		width = rendition.dims and rendition.dims[1] or 0,
		height = rendition.dims and rendition.dims[2] or 0,
		preview = rendition.preview or gif.preview or gif.url,
	}
end

local function giphy_gif(item, format)
	local images = item.images or {}
	local original = images.original or {}
	local fixed = images.fixed_height or {}
	local src = fixed[giphy_format(format)]
	if not original.url or not src or not item.url then
		return nil
	end
	return {
		id = item.id,
		title = item.title or "",
		url = item.url,
		gif_src = original.url,
		src = src,
		width = tonumber(fixed.width) or 0,
		height = tonumber(fixed.height) or 0,
		preview = (images.fixed_height_still or {}).url or original.url,
	}
end

local function locale_of(request)
	return query_of(request.url, "locale") or "en-US"
end

local function tenor_url(path, request, params)
	return $"https://api.tenor.com/v1/{path}?key={TENOR_KEY}&locale={encode(locale_of(request):gsub("-", "_"))}"
		.. params
end

local function giphy_url(path, request, params)
	return $"https://api.giphy.com/v1/gifs/{path}?api_key={GIPHY_KEY}&lang={encode(locale_of(request):match("^%a+") or "en")}"
		.. params
end

local function provider_url(provider, kind, query, request)
	local search = $"&limit={LIMIT}&q={encode(query)}"
	if provider == "tenor" then
		if kind == "trending" then
			return tenor_url("trending", request, $"&limit={LIMIT}")
		elseif kind == "suggest" then
			return tenor_url("search_suggestions", request, $"&limit={SUGGESTION_LIMIT}&q={encode(query)}")
		elseif kind == "categories" then
			return tenor_url("categories", request, "&type=featured")
		end
		return tenor_url("search", request, search)
	end
	if kind == "trending" then
		return giphy_url("trending", request, $"&limit={LIMIT}")
	elseif kind == "suggest" then
		return giphy_url("search/tags", request, $"&limit={SUGGESTION_LIMIT}&q={encode(query)}")
	elseif kind == "categories" then
		return giphy_url("categories", request, "")
	end
	return giphy_url("search", request, search)
end

local function gifs_from(provider, body, format)
	local gifs = astral.json.array()
	local items = provider == "tenor" and (body and body.results) or (body and body.data)
	for _, item in ipairs(items or {}) do
		local gif = provider == "tenor" and tenor_gif(item, format) or giphy_gif(item, format)
		if gif then
			gifs[#gifs + 1] = gif
		end
	end
	return gifs
end

local function suggestions_from(provider, body)
	local suggestions = astral.json.array()
	for _, item in ipairs((body and (provider == "tenor" and body.results or body.data)) or {}) do
		local text = provider == "tenor" and item or (type(item) == "table" and item.name)
		if type(text) == "string" then
			suggestions[#suggestions + 1] = text
		end
	end
	return suggestions
end

local function category_of(provider, item)
	if provider == "tenor" then
		return item.searchterm, item.image
	end
	local images = type(item.gif) == "table" and item.gif.images or {}
	return item.name, (images.fixed_height or images.original or {}).url
end

local function categories_from(provider, body)
	local categories = astral.json.array()
	for _, item in ipairs((body and (provider == "tenor" and body.tags or body.data)) or {}) do
		local name, src = category_of(provider, item)
		if type(name) == "string" and type(src) == "string" then
			categories[#categories + 1] = { name = name, src = src }
		end
	end
	if #categories == 0 then
		return nil
	end
	return { categories = categories, gifs = { { src = categories[1].src } } }
end

local function body_for(provider, kind, json, format)
	if kind == "suggest" then
		return suggestions_from(provider, json)
	elseif kind == "categories" then
		return categories_from(provider, json)
	end
	return gifs_from(provider, json, format)
end

local function respond(request, body)
	astral.net.respond(request.id, {
		status = 200,
		headers = { ["content-type"] = "application/json" },
		body = astral.json.encode(body),
	})
end

local function answer(request, kind)
	local provider = tostring(astral.settings.get("provider", "tenor"))
	if provider == "discord" then
		return nil
	end
	local query = query_of(request.url, "q") or query_of(request.url, "query") or ""
	if (kind == "search" or kind == "suggest") and query == "" then
		return nil
	end
	if kind == "categories" and categories_cache[provider] then
		respond(request, categories_cache[provider])
		return astral.net.HOLD
	end
	astral.net.request({ url = provider_url(provider, kind, query, request) }, function(response)
		local json = response
			and tonumber(response.status) == 200
			and (response.json or astral.json.decode(response.body or ""))
		local body = json and body_for(provider, kind, json, media_format(request))
		if not body then
			astral.net.release(request.id)
			return
		end
		if kind == "categories" then
			categories_cache[provider] = body
		end
		respond(request, body)
	end)
	return astral.net.HOLD
end

local function report_share(request)
	if astral.settings.get("provider", "tenor") != "tenor" then
		return nil
	end
	local body = astral.json.decode(request.body or "") or {}
	if body.id then
		astral.net.request({
			url = tenor_url("registershare", request, $"&id={encode(body.id)}&q={encode(body.q or "")}"),
		}, function() end)
	end
	return nil
end

local function next_provider(current)
	for index, provider in ipairs(PROVIDERS) do
		if provider == current then
			return PROVIDERS[index % #PROVIDERS + 1]
		end
	end
	return PROVIDERS[1]
end

local function showing_gifs(id)
	local node = astral.ui.node(id)
	for _ = 1, 8 do
		local parent = node and node.parent and astral.ui.node(node.parent)
		if not parent then
			return false
		end
		for index, child in ipairs(parent.children) do
			local sibling = child == node.id and parent.children[index + 1] and astral.ui.node(parent.children[index + 1])
			local first = sibling and sibling.children[1] and astral.ui.node(sibling.children[1])
			if first and first.label == "Categories" then
				return true
			end
		end
		node = parent
	end
	return false
end

astral.ui.insert({ id = "expression.search", path = "^^" }, function(node)
	if not node.node or not showing_gifs(node.node) then
		return nil
	end
	local provider = astral.settings.get("provider", "tenor")
	return {
		type = astral.InsertNodeType.View,
		row = true,
		align = astral.Align.Center,
		justify = astral.Justify.Center,
		width = 40,
		height = 40,
		fixed = true,
		action = BUTTON_ACTION,
		label = t("PROVIDER_BUTTON_LABEL", {
			provider = t(PROVIDER_NAMES[provider]),
			next = t(PROVIDER_NAMES[next_provider(provider)]),
		}),
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = "res://ic_mana_gif",
				width = ICON_SIZE,
				height = ICON_SIZE,
				color = ICON_COLOR,
			},
		},
	}
end, function()
	local provider = next_provider(astral.settings.get("provider", "tenor"))
	astral.settings.set("provider", provider)
	astral.ui.tooltip(t(PROVIDER_NAMES[provider]))
	astral.ui.refresh()
end)

astral.net.intercept({
	method = "GET",
	path = "^/api/v%d+/gifs/search$",
	request = |request| -> answer(request, "search"),
})

astral.net.intercept({
	method = "GET",
	path = "^/api/v%d+/gifs/trending%-gifs$",
	request = |request| -> answer(request, "trending"),
})

astral.net.intercept({
	method = "GET",
	path = "^/api/v%d+/gifs/suggest$",
	request = |request| -> answer(request, "suggest"),
})

astral.net.intercept({
	method = "GET",
	path = "^/api/v%d+/gifs/trending$",
	request = function(request)
		astral.ui.refresh()
		return answer(request, "categories")
	end,
})

astral.net.intercept({
	method = "GET",
	path = "^/api/v%d+/integrations/[^/]+/search$",
	request = |request| -> answer(request, "search"),
})

astral.net.intercept({
	method = "POST",
	path = "^/api/v%d+/gifs/select$",
	request = report_share,
})
