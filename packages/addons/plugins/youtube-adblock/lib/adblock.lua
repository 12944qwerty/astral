return [[
(function () {
try {
var domains = ["youtube.com","youtube-nocookie.com"];
var host = String(location.hostname || '').toLowerCase();
var onYoutube = domains.some(function (domain) {
	return host === domain || host.slice(-domain.length - 1) === '.' + domain;
});
if (!onYoutube || window.__astralYoutubeAdblock) return;
window.__astralYoutubeAdblock = true;

var adKeys = ["adPlacements","playerAds","adSlots"];

function stripAds(value) {
	if (!value || typeof value !== 'object') return;
	for (var key in value) {
		if (!Object.prototype.hasOwnProperty.call(value, key)) continue;
		if (adKeys.indexOf(key) !== -1) value[key] = [];
		else if (typeof value[key] === 'object') stripAds(value[key]);
	}
}

var nativeParse = JSON.parse;
JSON.parse = function () {
	var parsed = nativeParse.apply(JSON, arguments);
	stripAds(parsed);
	return parsed;
};

if (typeof Response !== 'undefined' && Response.prototype && Response.prototype.json) {
	var nativeJson = Response.prototype.json;
	Response.prototype.json = function () {
		return nativeJson.apply(this, arguments).then(function (parsed) {
			stripAds(parsed);
			return parsed;
		});
	};
}

function hideElements() {
	var style = document.createElement('style');
	style.textContent = ["#__ffYoutube1","#__ffYoutube2","#__ffYoutube3","#__ffYoutube4",
"#feed-pyv-container","#feedmodule-PRO","#homepage-chrome-side-promo","#merch-shelf","#offer-module",
"#pla-shelf > ytd-pla-shelf-renderer[class=\"style-scope ytd-watch\"]","#pla-shelf","#premium-yva",
"#promo-info","#promo-list","#promotion-shelf",
"#related > ytd-watch-next-secondary-results-renderer > #items > " +
"ytd-compact-promoted-video-renderer.ytd-watch-next-secondary-results-renderer",
"#search-pva","#shelf-pyv-container","#video-masthead","#watch-branded-actions","#watch-buy-urls",
"#watch-channel-brand-div","#watch7-branded-banner","#YtKevlarVisibilityIdentifier",
"#YtSparklesVisibilityIdentifier",".carousel-offer-url-container",".companion-ad-container",
".GoogleActiveViewElement",".list-view[style=\"margin: 7px 0pt;\"]",
".promoted-sparkles-text-search-root-container",".promoted-videos",".searchView.list-view",
".sparkles-light-cta",".watch-extra-info-column",".watch-extra-info-right",
".ytd-carousel-ad-renderer",".ytd-compact-promoted-video-renderer",".ytd-companion-slot-renderer",
".ytd-merch-shelf-renderer",".ytd-player-legacy-desktop-watch-ads-renderer",
".ytd-promoted-sparkles-text-search-renderer",".ytd-promoted-video-renderer",
".ytd-search-pyv-renderer",".ytd-video-masthead-ad-v3-renderer",
".ytp-ad-action-interstitial-background-container",".ytp-ad-action-interstitial-slot",
".ytp-ad-image-overlay",".ytp-ad-overlay-container",".ytp-ad-progress",".ytp-ad-progress-list",
"[class*=\"ytd-display-ad-\"]","[layout*=\"display-ad-\"]",
"a[href^=\"http://www.youtube.com/cthru?\"]","a[href^=\"https://www.youtube.com/cthru?\"]",
"ytd-action-companion-ad-renderer","ytd-banner-promo-renderer","ytd-compact-promoted-video-renderer",
"ytd-companion-slot-renderer","ytd-display-ad-renderer","ytd-promoted-sparkles-text-search-renderer",
"ytd-promoted-sparkles-web-renderer","ytd-search-pyv-renderer","ytd-single-option-survey-renderer",
"ytd-video-masthead-ad-advertiser-info-renderer","ytd-video-masthead-ad-v3-renderer",
"YTM-PROMOTED-VIDEO-RENDERER"].join(', ') + ' { display: none !important; }';
	(document.head || document.documentElement).appendChild(style);
}

function hideDynamicAds() {
	document.querySelectorAll("#contents > ytd-rich-item-renderer ytd-display-ad-renderer").forEach(function (element) {
		var row = element.parentNode && element.parentNode.parentNode;
		if (row && row.localName === 'ytd-rich-item-renderer') row.style.display = 'none';
	});
}

function autoSkipAds() {
	if (!document.querySelector('.ad-showing')) return;
	var video = document.querySelector('video');
	if (!video || !video.duration) return;
	video.currentTime = video.duration;
	setTimeout(function () {
		var skipButtons = "button.ytp-ad-skip-button, button.ytp-ad-skip-button-modern, " +
			"button.ytp-skip-ad-button";
		var skip = document.querySelector(skipButtons);
		if (skip) skip.click();
	}, 100);
}

function onDomChange() {
	hideDynamicAds();
	autoSkipAds();
}

function watchPage() {
	hideElements();
	onDomChange();
	new MutationObserver(onDomChange).observe(document.documentElement, { childList: true, subtree: true });
}

if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', watchPage, { once: true });
else watchPage();
} catch (error) {}
})();
]]
