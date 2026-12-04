local TRUST_CHECKBOX = "masked-link-trust"
local VISIT_BUTTON = 1
local PRESS_DELAY_MS = 50
local REPEAT_GUARD_MS = 1000

local last_press = -REPEAT_GUARD_MS

local function visit_site()
	local now = astral.time.now_ms()
	if now - last_press < REPEAT_GUARD_MS then
		return
	end
	last_press = now
	astral.time.after(PRESS_DELAY_MS, function()
		if not astral.ui.press(TRUST_CHECKBOX, { after = VISIT_BUTTON }) then
			astral.log($"Failed to press Visit Site after {TRUST_CHECKBOX}")
		end
	end)
end

astral.ui.patch({ id = TRUST_CHECKBOX }, function()
	visit_site()
	return nil
end)
