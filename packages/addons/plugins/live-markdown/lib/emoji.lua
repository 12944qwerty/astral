local MAX_EMOJI = 48
local MAX_CANDIDATES = 64

local function url(id, animated)
	return "https://cdn.discordapp.com/emojis/" .. id .. (animated and ".gif" or ".png") .. "?size=96"
end

local function named(name, guild_id)
	local lookup = astral.discord.emoji_named
	if type(lookup) ~= "function" then
		return nil
	end
	return lookup(name, guild_id)
end

local function runs(text, context)
	local found = {}
	local guild_id = type(context) == "table" and context.guild_id or nil
	local cursor = 1
	local candidates = 0
	while cursor <= #text and #found < MAX_EMOJI and candidates < MAX_CANDIDATES do
		local start, stop, animated, _, id = text:find("<(a?):([%w_]+):(%d+)>", cursor)
		local short_start, short_stop, name = text:find(":([%w_]+):", cursor)
		if short_start and (not start or short_start < start) then
			candidates = candidates + 1
			local emoji = #name >= 2 and named(name, guild_id) or nil
			if emoji then
				found[#found + 1] = {
					start = short_start,
					length = short_stop - short_start + 1,
					style = "image",
					image = url(emoji.id, emoji.animated),
				}
			end
			cursor = short_stop + 1
		elseif start then
			candidates = candidates + 1
			found[#found + 1] =
				{ start = start, length = stop - start + 1, style = "image", image = url(id, animated == "a") }
			cursor = stop + 1
		else
			break
		end
	end
	return found
end

return { runs = runs }
