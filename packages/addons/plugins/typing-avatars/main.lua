local CDN = "https://cdn.discordapp.com"
local DEFAULT_AVATARS = 6

local function hashed(value)
	return type(value) == "string" and value != ""
end

local function avatar_url(id, guild_id)
	local member = guild_id and astral.discord.member(guild_id, id)
	if member and hashed(member.avatar) then
		return string.format("%s/guilds/%s/users/%s/avatars/%s.webp?size=48", CDN, guild_id, id, member.avatar)
	end
	local user = astral.discord.user(id)
	if user and hashed(user.avatar) then
		return string.format("%s/avatars/%s/%s.webp?size=48", CDN, id, user.avatar)
	end
	local number = math.tointeger(tonumber(id)) or 0
	return string.format("%s/embed/avatars/%d.png", CDN, (number >> 22) % DEFAULT_AVATARS)
end

astral.ui.style_text(function(node)
	if node.kind != astral.TextKind.Typing or not node.user_id then
		return nil
	end
	return { image = avatar_url(node.user_id, node.guild_id), round = true }
end)
