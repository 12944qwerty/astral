local text = string.rep("Hello <@123456789012345678> check https://example.com/path?query=1 and :emoji: ", 400)
local started = os.clock()
for round = 1, 60 do
	local mentions = 0
	for _ in text:gmatch("<@(%d+)>") do
		mentions = mentions + 1
	end
	local stripped = text:gsub("https?://[%w%./%?=&]+", "[link]")
	local emoji = select(2, stripped:gsub(":(%w+):", "%1"))
	assert(mentions == 400 and emoji == 400 and round > 0)
end
print(string.format("%.2f", (os.clock() - started) * 1000))
