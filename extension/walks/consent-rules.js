/*! @duckduckgo/autoconsent 18.9.0, MPL-2.0 (https://mozilla.org/MPL/2.0/), https://github.com/duckduckgo/autoconsent (unmodified below the bridge) */
if (!globalThis.__impeccableConsent) {
(function consentBridge(rules, config) {
  const w = globalThis;
  if (w.__impeccableConsent)
    return;
  const state = { cmp: null, popup: !1, result: null, done: !1, error: null, since: typeof performance === "object" ? performance.now() : 0 };
  w.__impeccableConsent = state;
  const reply = (message) => Promise.resolve().then(() => typeof w.autoconsentReceiveMessage === "function" ? w.autoconsentReceiveMessage(message) : void 0);
  w.autoconsentSendMessage = (message) => {
    if (!message || typeof message !== "object")
      return;
    switch (message.type) {
      case "init":
        return reply({ type: "initResp", config, rules });
      case "cmpDetected":
        state.cmp = String(message.cmp ?? "").slice(0, 80) || null;
        return;
      case "popupFound":
        state.popup = !0;
        state.cmp = String(message.cmp ?? "").slice(0, 80) || state.cmp;
        return;
      case "optOutResult":
        state.result = message.result ? "declined" : "not-declined";
        if (!message.result)
          state.done = !0;
        return;
      case "autoconsentDone":
        state.done = !0;
        if (message.isCosmetic)
          state.result = "hidden";
        state.cmp = String(message.cmp ?? "").slice(0, 80) || state.cmp;
        return;
      case "autoconsentError":
        state.error = String(message.details?.msg ?? message.details ?? "error").slice(0, 200);
        return;
      default:
        return;
    }
  };
})({ compact: {"v":1,"s":[".c-simple-popup:has(.c-cookie-popup)",".c-cookie-popup [data-role=refuse-cookies]",".c-cookie-popup","#cookie_box:has(a[href=\"https://1fichier.com/cgu.html\"])","#cookie_box a[href=\"https://1fichier.com/cgu.html\"] ~ a.cookie_box_close","#cookie_box","div:has(> div > a[href*=\"law.2gis.\"][href*=\"/privacy/cookie\"])","div:has(> div > a[href*=\"law.2gis.\"][href*=\"/privacy/cookie\"]) > div:last-child","dialog.cookie-consent","dialog.cookie-consent form.cookie-consent__form","dialog.cookie-consent form.cookie-consent__form button[value=no]","dialog.cookie-consent form.cookie-consent__form button.cookie-consent__options-toggle","dialog.cookie-consent form.cookie-consent__form button[value=\"save_options\"]","#abe-gdpr-banner #gdpr-banner-component","#abe-gdpr-banner #gdpr-banner-component-decline-btn","#gdpr-banner-component","#gdpr-banner-component-decline-btn","abeconsent=%221%3A1%2C2%3A0%2C3%3A0%2C4%3A0%22","div[id$=\"_cookie_box\"]:has(a[onclick^=\"accept_\"][onclick*=\"_cookie_box()\"])","div[id$=\"_cookie_box\"] a[onclick^=\"accept_\"][onclick*=\"_cookie_box()\"]","#acconsento-click .acconsento-click-overlay-dialog","#acconsento-click .acconsento-click-consent-banner","#acconsento-click-button-necessary-only [role=button]","#acconsento-click .acconsento-click-consent-banner .el-acconsento-dialog__headerbtn","acconsento-clicked=1","tracking%3D0%26marketing%3D0",".bc-content-modal:has([class*=\"_cookieFooter_\"])",".bc-content-modal [class*=\"_cookieFooter_\"]",".bc-content-modal [class*=\"_cookieFooter_\"] button:first-child","%222%22%3Afalse","div.acris-cookie-consent","[data-acris-cookie-consent]",".acris-cookie-consent.is--modal","#ccAcceptOnlyFunctional",".bg-modal:has(.preferences-modal)",".bg-modal .preferences-modal .content button.btn-ghost.is-neutral",".bg-modal .preferences-modal",".preferences-modal .content button.btn-ghost.is-neutral","cookie_consent_v2_0_marketing_third_party=0","#__cmp_overlay","#__cmp_body","#__cmp_body .cmpButtonLink","#__cmp_body .cmpLayer","#__cmp_body .cmpLayer .vue-js-switch","#__cmp_body .vue-js-switch.toggled .v-switch-input","#__cmp_body .manageLink:not(.buttonDisabled)","#__cmp_body .manageLink","#__cmp_body .rejectLink",".adn-window.adn-message",".adn-window.adn-message .adn-footer button[onclick*='saveAll(false)']","#cookie-banner","#adopt-controller-button","#adopt-reject-all-button","#adroll_consent_container","#adroll_consent_reject","__adroll_fpc","adstate-settings-component",".cookie-consent-modal",".cookie-consent-modal [data-cy=cookie-consent-accept-all-button]",".cookie-consent-modal [data-cy=cookie-consent-reject-button]",".cookie-consent-modal [data-cy=cookie-consent-manage-settings]",".cookie-consent-modal [data-cy=cookie-consent-manage-settingsFR]",".cookie-consent-modal [data-cy=cookie-consent-accept-selected-button]",".cookie-consent-modal .cookie-selection.--full input[type=checkbox]:checked:not(:disabled)","cookie_consent=00","cookie_consent=10",".alertaModal .msg.cookies",".alertaModal .msg.cookies #rechazaCookies","aceptaCookies=false",".alert-bar[data-alert-api$=\"api/alertnotification\"]:is(.alert-bar--notification, .alert-bar--cookie-message, #alert-COOKIES)","#cookieConsent #cookiesButtomCustomize","#cookieCustomizeWrap","#cookieAnalyticsChk:checked","#cookieAnalyticsChk","#cookieConsent #cookiesButtomAccept[data-mode='custom']","Analytics=no",".amgdprcookie-bar-container",".amgdprcookie-bar-container [data-amgdprcookie-js=\"accept\"]:not([disabled])",".amgdprcookie-bar-container [data-amgdprcookie-js=\"decline\"]",".amgdprcookie-bar-container [data-amgdprcookie-js=\"decline\"]:not([disabled])",".amgdprcookie-bar-container [data-amgdprcookie-js=\"settings\"], .amgdprcookie-bar-container [data-amgdprcookie-js=\"custom_settings\"]",".amgdprcookie-settings-form",".amgdprcookie-settings-form input.amgdprcookie-input:checked:not([disabled])",".amgdprcookie-settings-form .amgdprcookie-done","#am-cookie-bar [x-ref=\"am-cookie-bar\"]","#am-cookie-bar > [x-bind^=\"overlay\"], #am-cookie-bar [data-dialog-ref-name=\"am-cookie-bar\"]","#am-cookie-bar[style*=\"translateY(100%)\"]","[x-ref=\"am-cookie-bar-settings\"] :is([x-ref=\"ambar-settings-done\"], button[\\@click*=\"cookiebar-action-accept\"])","#am-cookie-bar [x-ref=\"am-cookie-bar\"] :is([data-dispatch-action=\"cookiebar-action-accept\"], .ambar-btn-decline)","#am-cookie-bar [x-ref=\"am-cookie-bar\"] :is([data-dispatch-action=\"cookiebar-action-settings\"], .ambar-btn-settings)","[x-ref=\"am-cookie-bar-settings\"] input[type=\"checkbox\"]","[x-ref=\"am-cookie-bar-settings\"] input[type=\"checkbox\"]:checked:not([disabled])","#am-cookie-bar [x-ref=\"am-cookie-bar\"] :is(button[\\@click=\"closeCookieBarHandler\"], button[\\@click*=\"close-cookie-bar\"])",".amgdprcookie-modal-container #amgdprcookie-form-sidebar",".amgdprcookie-modal-container._show",".amgdprcookie-modal-container._show [data-amgdprcookie-js=\"decline\"]",".amgdprcookie-modal-container._show [data-amgdprcookie-js=\"decline\"]:not([disabled])",".amgdprcookie-modal-container._show input.amgdprcookie-input:checked:not([disabled])",".amgdprcookie-modal-container._show [data-amgdprcookie-js=\"accept\"]:not([disabled])","[data-test-id=\"consentModal\"] [data-test-id=\"consentBtn\"]","[data-test-id=\"consentModal\"] button[aria-label=\"Continue without accepting cookies\"]","[data-test-id=\"consentModal\"] button[aria-label=\"Close cookie consent card popup\"]","[data-test-id=\"consentModal\"]","#sp-cc-wrapper,[data-action=sp-cc],span[data-action=\"sp-cc\"][data-sp-cc*=\"rejectAllAction\"]","#sp-cc-wrapper *,[data-action=sp-cc],span[data-action=\"sp-cc\"][data-sp-cc*=\"rejectAllAction\"]","#sp-cc-rejectall-link","#user-consent-management-granular-banner-overlay","[data-testid=granular-banner-button-decline-all]","#BannerRegion > #Banner_consent_0","#BannerRegion > #bannerOverlay","#BannerRegion > #Banner_consent_0 #rejectAllBtn","[data-testid='consent-banner']:has(a[href='https://www.anthropic.com/legal/cookies'])","[data-testid='consent-banner'] button[data-testid='consent-reject']","anthropic-consent-preferences","iframe[srcdoc*='cdn.appconsent.io/tcf2-clear/']","script[src*='cdn.appconsent.io/tcf2-clear/'][src*='core.bundle.js']","iframe[srcdoc*='frame-root']","script[src*='cdn.appconsent.io/tcf2/'][src*='core.bundle.js']","#consent-tracking","#consent-tracking .decline.btn",".modal-open bahf-cookie-disclaimer-dpl3","bahf-cookie-disclaimer-dpl3","bahf-cookie-disclaimer-dpl3:not([aria-hidden=true])","cookie_consent=denied",".Dialog:has(.ConsentManager)",".ConsentManager[data-controller~='consent-manager']",".ConsentManager button[data-action*='consent-manager#denyAll']","arto-consent=signature","dialog[data-testid=\"cookie-message-modal\"]","[data-testid=\"cookie-message-bottom-sheet\"]","[data-testid=\"cookie-message-bottom-sheet-overlay\"]","dialog[data-testid=\"cookie-message-modal\"] button[data-testid=\"decline-all-cookies\"], [data-testid=\"cookie-message-bottom-sheet\"] button[data-testid=\"decline-all-cookies\"]","dialog[data-testid=\"cookie-message-modal\"], [data-testid=\"cookie-message-bottom-sheet\"]","#gdpr_area","#gdpr_area .gdpr_area_inner","#gdpr_area .gdpr_btn_agree, #gdpr_area #gdpr_btn_agree","is_gdpr_agree=1","#cookie_consent","#cookie_consent_manage_rec","#cookie_consent_manager_confirm",".cookie_consent_manager_accept_req","#cookie_consent_manage","#cookie_consent_manager input[type=checkbox]:checked:not(:disabled)","air_cookie_consent=","false}","#divCookieInfo","#divCookieInfo #ctl00_CookieInfo_btnLinkNO"," - OFF - ","div[role=\"region\"][aria-label=\"Cookie notice\"][data-astro-cid-fzbxxtek]","div[role=\"region\"][aria-label=\"Cookie notice\"][data-astro-cid-fzbxxtek] > button[data-astro-cid-fzbxxtek]","#cookie-policy-info,#cookie-policy-info-bg","#cookie-policy-info button","#cookie-policy-info .btn-reject","#cookie-policy-info .btn-setting","#cookie-policy-info .btn-ok","div.nvcookies[data-nvcookies]","div.nvcookies[data-nvcookies] .consent-reject","div.nvcookies[data-nvcookies]:not(.nvcookies--hide)","\"wanted\":false","#RodoCookiesInfoFirst","#RodoCookiesInit","#RodoCookiesInfoFirst [data-type=\"disable-cookies-button\"], #RodoCookiesInit [data-type=\"disable-cookies-button\"], #RodoCookiesInfo [data-type=\"disable-cookies-button\"]","#RodoCookiesInfoFirst.in, #RodoCookiesInit.in, #RodoCookiesInfo.in","#RodoCookiesInfoFirst.in","#RodoCookiesInfoFirst [data-type=\"disable-cookies-button\"]","#RodoCookiesInit.in","#RodoCookiesInit [data-type=\"disable-cookies-button\"]","#RodoCookiesInfo [data-type=\"disable-cookies-button\"]","AtomStore[MARKETING_COOKIES_ACCEPTED]=0",".cookie-notice-container","hra-consent-layer-ui","hra-consent-layer-ui hra-cookie-buttons","hra-cookie-buttons [data-automation-id=\"consent-layer-accept-required\"]","div[data-popup-cookies][data-terms-cookies-popup-common]","div[data-popup-cookies][data-terms-cookies-popup-common] button[data-cookies=\"disallow_all_cookies\"]","all_marketing_cookies=denied","form[class*=\"a8c-cookie-banner\"][method=\"post\"]","form[class*=\"a8c-cookie-banner\"] div[class*=\"simple-options\"] a[class*=\"customize-button\"]","input[type=checkbox][checked]:not([disabled])","a[class*=\"accept-selection-button\"]","#as24-cmp-popup","#as24-cmp-popup [data-testid=\"as24-cmp-container\"]","#as24-cmp-popup [data-testid=\"as24-cmp-decline-all-button\"]","%22consents%22%3A%5B%5D%7D%2C%22vendor%22",".as-oil",".AvacyBanner",".as-oil, .AvacyBanner",".as-oil .as-js-reject-all, .AvacyBanner .as-js-reject-all",".as-oil .as-js-only-essentials",".as-oil .as-js-close-banner, .AvacyBanner .as-js-close-banner",".as-oil .as-js-advanced-settings","#as-oil-cpc .as-js-optin","#as-oil-cpc .as-js-btn-deactivate-all",".Avada-CookiesBar__OuterWrapper .Avada-CookiesBar_Container",".Avada-CookiesBar__OuterWrapper .Avada-CookiesBar_BtnDeny",".Avada-CookiesBar-Preferences__PopUp .Avada-CookiesBar_BtnDeny","\"analytics\":false,\"marketing\":false",".fusion-privacy-bar",".fusion-privacy-bar .fusion-privacy-bar-reject, .fusion-privacy-bar .fusion-privacy-choices input[type=\"checkbox\"]:not(:disabled)",".fusion-privacy-bar .fusion-privacy-bar-reject",".fusion-privacy-bar .fusion-privacy-choices input[type=\"checkbox\"]:checked:not(:disabled)",".fusion-privacy-bar .fusion-privacy-bar-acceptance","#avg-cookiebanner","__avgAskUser=false","#avg-cookiebanner:not(.state-close)","#avg-cookiebanner .rejectAll","#avg-cookiebanner .avg-cookie:checked","#avg-cookiebanner .banner-panel .close","#avg-cookiebanner .save","#ACClayerBackground","#ACClayerBackground #ACCsmallCookieLayer","#ACCsmallCookieLayer, #ACCtabedCookieLayer","#ACCsmallCookieLayer","#ACCsmallCookieLayer .kkACCButtonLearnMore","#ACCdetailsSaveButton","#ACCtabedCookieLayer .kkACCSwitchLabel input:checked","#ACCtabedCookieLayer .kkACCSwitchLabel:has(input:checked)","=1000,","#awsccc-cb-content","#awsccc-cs-container","#awsccc-cs-modalOverlay","#awsccc-cs-container-inner","button[data-id=awsccc-cb-btn-decline]","button[data-id=awsccc-cb-btn-customize]","input[aria-checked]","input[aria-checked=true]","button[data-id=awsccc-cs-btn-save]",".axeptio_widget,.axeptio_mount",".axeptio-widget--open",".axeptio_mount .axeptio_widget","%22$$completed%22:false",".axeptio_mount .needsclick","button#axeptio_btn_dismiss,button.ax-discardButton,.ax-widget-relifted [data-testid=widget-header] > button,button#axeptio_btn_close","button#axeptio_btn_dismiss,button.ax-discardButton,.ax-widget-relifted [data-testid=widget-header] > button","button#axeptio_btn_close","axeptio_authorized_vendors=%2C%2C","body > [style*='--ax-primary-color']","script[src*='axept.io/tcf/']","#cookie_consent_wrapper, #cookie_consent_min_wrapper, #manage_cookie_consent_modal","#cookie_consent_wrapper:not(.hideConsent)","#cookie_consent_wrapper #consent_accept_essential, #manage_cookie_consent_modal #modal_consent_accept_essential","#cookie_consent_wrapper.non_cookie_consent_wrapper #js_cookieBannerCloseBtn","#cookie_consent_wrapper #consent_accept_essential","#cookie_consent_wrapper #js_cookieBannerCloseBtn","#manage_cookie_consent_modal #modal_consent_accept_essential","#cookie_consent_min_wrapper #close_minimized_banner","cookieConsent=1","cookieConsent=5",".b-cookie.is-open",".cookie-alert.t-dark","#cookie-accept-necessary",".cookie-alert .checkbox__input:checked:not(:disabled)",".cookie-alert__button button","#banner-privacy","#banner-privacy #cb-RejectAll","cookiepolicy=1-",".bannerCookie:has(#decline-text)",".bannerCookie #decline-text[onclick^=\"declineAllCookies\"]","||adv","[id$=\"bathnes-cookie-consent-banner\"] #cookie-banner","[id$=\"bathnes-cookie-consent-banner\"] #cookie-banner button[onclick^=\"rejectCookies\"]","#cookie.modal","#cookie.modal #btn_cookie_submit","#cookie.modal #cookie_stat:checked","#cookie.modal #cookie_stat","iabbb-cookies-message > section","iabbb-cookies-message","iabbb-cookies-message > section [name='allow-all']","iabbb-cookies-message > section button.bds-button-unstyled","iabbb-cookies-message dialog[open]","iabbb-cookies-message dialog fieldset input[type=radio][value=false]:not(:checked)","iabbb-cookies-message dialog button.bds-button","iabbb-cookies-message > section button.bds-button:not([name])",".cookiesgdpr__base:has(.cookiesgdpr__rejectbtn)",".cookiesgdpr__base .cookiesgdpr__rejectbtn",".cookiesgdpr__base .cookiesgdpr__wrapper","\"analitica\":false","#overlay-policy","#overlay-policy #policy_pop_close .fa-times-circle","#overlay-policy #policy_pop_close","showpopuppolicy=No","beetle-tracking-consent-modal","\"bt_marketing\":false",".cookie_info:has(#cookie_no.cookie_btn)",".cookie_info #cookie_no.cookie_btn","no_cookie=1","#mfn-consent-mode","#mfn-consent-mode #consent_deny","body.mfn-cookies-open #mfn-consent-mode .mfn-cookies-popup","%22analytics_storage%22%3A%22denied%22","#cookie-banner[data-testid=cookie-banner]","[data-testid=dialog-container-cookie-settings-modal]","#cookie-banner[data-testid=cookie-banner] [data-testid=cookie-settings-button]","[data-testid=dialog-container-cookie-settings-modal] [data-testid=cookie-settings-confirm]","[data-testid=dialog-container-cookie-settings-modal] [data-testid=cookie-reject-all]","[data-testid=dialog-container-cookie-settings-modal] input[type=checkbox]:checked","C0002%3A0","C0004%3A0","#consent-manager","#consent-manager button","#consent-manager button:nth-child(2)","tracking-preferences","#bc-cmp-host","#bc-cmp-host-auto","#bigidcmp-banner-widget","bigidcmp-consent-","marketing=false","#bnp_container","#bnp_cookie_banner","#bnp_btn_accept,#bnp_btn_reject","#bnp_btn_reject","AD=0","#binogi_cookie_notice","#binogi_cookie_notice #cnreject","#cconsent-modal","#cconsent-modal .ccm__footer .consent-givenone","#cconsent-modal.ccm--visible .ccm__footer .consent-givenone",".cookie-notification","#blocksy-ext-cookies-consent-styles-css",".cookie-notification .ct-cookies-decline-button","blocksy_cookies_consent_accepted=no","#cookieChoiceInfo.cookie-choices-info","#cookieChoiceInfo.cookie-choices-info #cookieChoiceDismiss","#cookieChoiceInfo #cookieChoiceDismiss","displayCookieNotice=y","#cookie_banner:has(#cookie_essential)","#cookie_banner #cookie_buttons #cookie_essential","#cookie_banner #cookie_essential","#cookie_banner","#CookieConsentContainer:has(#BtnCCPrefs) > .container","#CookieConsentContainer #BtnCCPrefs","#CookieConsentContainer #BtnCCAll","#CookieConsentContainer #BtnCCNone","#CookieConsentPanel #BtnCCSave","#ConsentAnalytics:checked","#ConsentAnalytics","#ConsentThirdParty:checked","#ConsentThirdParty","-saved=true","-analytics=true","#cookie-consent-banner","#ccpa-consent-banner","#cookie-consent-banner [data-id=\"cookie-consent-banner-modal\"]","#cookie-consent-banner .banner-gdpr, #cookie-consent-banner #gdpr-modal","#ccpa-consent-banner [data-id=\"btn-close-ccpa\"]","#cookie-consent-banner [data-id=\"btnGdprRejectAll\"], #cookie-consent-banner [data-id=\"btn-contd-without-accpting\"]","#cookie-consent-banner [data-id=\"pre-banner-btn\"]","#cookie-consent-banner [data-id=\"cookie-consent-banner-modal\"] input[type=\"checkbox\"]:checked:not(:disabled)","#cookie-consent-banner [data-id=\"btn-save-preference\"]",".bn_cookies:has(#bn_cookies__button-accept)",".bn_cookies #bn_cookies__button-accept","#BorlabsCookieBox","._brlbs-block-content,.brlbs-cmpnt-dialog","._brlbs-bar-wrap,._brlbs-box-wrap,.brlbs-cmpnt-dialog",".brlbs-btn-accept-only-essential,a[data-cookie-refuse],.brlbs-btn-save,#CookieBoxSaveButton,.brlbs-cmpnt-close-button[data-borlabs-cookie-actions=\"close-button\"],a[data-cookie-individual]",".brlbs-btn-accept-only-essential,a[data-cookie-refuse]",".brlbs-btn-save,#CookieBoxSaveButton",".brlbs-cmpnt-close-button[data-borlabs-cookie-actions=\"close-button\"]","a[data-cookie-individual]",".cookie-preference","input[data-borlabs-cookie-checkbox]:checked","#CookiePrefSave","dock-privacy-settings",".js-cookie-consent:has(.js-cookie-consent-reject)",".js-cookie-consent .js-cookie-consent-reject",".js-cookie-consent:not(.is-hidden) .js-cookie-consent-reject","#cookie-panel-banner","#cookie-panel-banner-reject-button","no.bouvet.app.cookiepanel-cookie-control","#boxprivacy","#boxprivacy .closebox","#cconsent-bar","#cconsent-bar .consent-give","#cconsent-bar:not(.ccb--hidden) .consent-give","#cconsent-bar button.consent-decline","#cconsent-bar .ccb__edit","#ccm__footer__consent-modal-submit","#cconsent-modal .ccm__switch-group[aria-checked=\"true\"]","#cconsent-modal input.category-onoff:checked:not(:disabled)","#bs-gdpr-cookies-modal","#bs-gdpr-cookies-modal #bs-gdpr-cookies-modal-advanced-btn","#bs-gdpr-cookies-modal #bs-gdpr-cookies-modal-accept-btn","#bs-gdpr-cookies-modal-advanced-types","#bs-gdpr-cookies-modal-advanced-types input[type=checkbox]:checked:not(:disabled)","CookieShow=true","#bsw-consentCookie","#bsw-consentCookie .accept-btn","#bsw-consentCookie .manage-cookies-btn","#bsw-consentCookie .config-banner_section","#bsw-consentCookie input[type=checkbox]:checked:not(:disabled)","x-bsw-consentCookie",".cookie-banner #accept_all","#cookies_modal #third_party_cookies_toggle","#third_party_cookies_toggle:checked","#third_party_cookies_toggle","#cookies_modal #save_button",".cookie-banner:not(.d-none) #accept_all","third_party_cookies_accepted=False","cookie_banner_hidden=True",".cookiebanner--tablist","#cookiebanner[data-cookiebanner]",".cookiebanner [data-consent=\"acceptSelection\"]",".cookiebanner input[type=\"checkbox\"]:checked:not(:disabled)",".cookiebanner input[type=\"checkbox\"]:checked:not(:disabled) + label",".bpa-cookie-banner",".bpa-cookie-banner .bpa-module-full-hero",".bpa-close-button","cookie-allow-tracking=0",".cookie-modal","#notice-cookie-block","#notice-cookie-block #cm-selectSpecific","user_allowed_save_cookie=","#html-body #notice-cookie-block","#notice-cookie-block #btn-cookie-decline","#notice-cookie-block button[\\@click^='rejectAll']","#btn-cookie-manage","#notice-cookie-block input:checked","#btn-cookie-save","#html-body #notice-cookie-block, #notice-cookie",".bwr-cookie.js-cookie",".bwr-cookie.js-cookie .js-cookie-trigger",".bwr-cookie.js-cookie .bwr-cookie__buttons",".bwr-cookie.js-cookie input[data-cookie-option]:checked:not(:disabled)","ZnVuY3Rpb25hbCI6ZmFsc2UsInBlcnNvbmFsaXphdGlvbiI6ZmFsc2V9","#cookieconsent","#cookieconsent .cookiechoices .rejectcookies","ANALYTICALCONSENT=0","MARKETINGCONSENT=0","#ww_bzga_matomo_cookiebanner","#ww_bzga_matomo_cookiebanner .button-deny","#cookieBanner.c-banner","#cookieBanner.c-banner button[data-allow-cookies=false]","cookies_allow=false","div.c-cookie-message.fixed","div.c-cookie-message.fixed > div > button",".c-cookies[data-cookies]:has(button[data-cookies-submit])",".c-cookies[data-cookies] button[data-cookies-submit]","[data-testid='cookie-banner-root'][class*='c15t-'], [data-testid='consent-banner-root'][class*='c15t-'], [data-testid='cookie-banner-overlay'][class*='c15t-'], [data-testid='consent-banner-overlay'][class*='c15t-']","[data-testid='cookie-banner-root'][class*='c15t-'], [data-testid='consent-banner-root'][class*='c15t-']","[data-testid='cookie-banner-reject-button'], [data-testid='consent-banner-reject-button']","[data-testid='cookie-banner-customize-button'], [data-testid='consent-banner-customize-button']","[data-testid='consent-widget-footer-save-button']","[data-testid^='consent-widget-switch-'] input[type='checkbox']:checked:not(:disabled)","c.necessary:1","c15t=v=","c.marketing:1","mk=1.","#cbgccp-cookies-banner","#cbgccp-cookies-banner #cbg_ccp_cookie_refuse_optional_btn","cbg_ccp=necessary","#cookiesLayer","#cookiesLayerInn .act-cook[data-cook='2']","#cookiesLayerInn","#cookiesLayerConfig #btn_no_cookies","conf_cookies=2%3A2%3A2%3A2",".js-cookies-policy-alert",".js-cookies-policy-alert [class*=\"cookies-policy-alert-body\"] [onclick*=\"js-cookies-policy-alert\"]",".js-cookies-policy-alert [class*=\"cookies-policy-alert-body\"]",".cassie-cookie-module",".cassie-pre-banner","#cassie_pre_banner_text",".cassie-reject-all",".cc_banner-wrapper",".cc_banner",".cc-banner[data-cc-banner]",".cc-banner[data-cc-banner] button[data-cc-action=reject]",".cc-banner[data-cc-banner] button[data-cc-action=preferences]",".cc-preferences[data-cc-preferences]",".cc-preferences[data-cc-preferences] input[type=radio][data-cc-action=toggle-category][value=off]",".cc-preferences[data-cc-preferences] button[data-cc-action=reject]",".cc-preferences[data-cc-preferences] button[data-cc-action=save]",".ccConsentHolder",".ccConsentHolder .ccConsent .cookieSettings",".ccConsentHolder .ccConsent",".ccConsent .cookieTextHolderExtended .cookieSettings",".ccConsent .cookieTextHolder .cookieSettings",".ccConsent .cookie_settings_row .cookieButton:not(.all)",".ccConsent input.cookieswitch:not(:checked)","analytics_storage%22%3A%22disable","#ccm-widget.ccm-show","#ccm-widget","script[src*='ccm19'][src*='/app.js?apiKey=']","#ccm-widget .ccm--decline-cookies","#ccm-widget [data-ccm-modal='ccm-control-panel']","#ccm-control-panel .ccm--save-settings:not([data-full-consent='true'])",".ccoo-cc-root",".ccoo-cc-root #sn-b-save",".ccoo-cc-root .ccoo-cc-dialog",".ccoo-cc-root #sn-b-custom",".ccoo-cc-root #adv-cookies-3",".ccoo-cc-root #adv-cookies-3 input[type=checkbox]:checked","config=0","#js_cookie-consent-banner","#js_cookie-consent-banner .js_cookie-consent-necessary",".nesil-component-banner","cerezgo-app",".nesil-component-banner .nesil-banner",".nesil-component-banner .banner__reject-button, .nesil-component-banner .bruce_banner__reject-button, .nesil-component-banner .nesil-link-reject",".cfGdprCookieConsentPopup",".cfGdprCookieConsentPopup #cfGdprCookieConsentPopupSettings",".cfGdprCookieConsentPopup #cfGdprCookieConsentPopupSaveSettings",".cfGdprCookieConsentPopup__settings input[type=checkbox]:checked","CF_GDPR_COOKIE_CONSENT_PERFORMANCE=0","CF_GDPR_COOKIE_CONSENT_SOCIAL=0","CF_GDPR_COOKIE_CONSENT_MARKETING=0",".c24-cookie-consent-wrapper",".c24-cookie-consent-wrapper .c24-cookie-consent-functional",".c24-cookie-consent-notice","[data-modal-content]:has([data-toggle-target^='cookie'])","[data-toggle-target^='cookie']","[data-cookie-dismiss-all]",".chefcookie",".chefcookie .chefcookie__buttons",".chefcookie .chefcookie__box",".chefcookie .chefcookie__buttons a[href=\"#chefcookie__decline\"]","hide_prompt=1",".gdpr-modal:has(img[src*=\".ciaopeople.it/\"])",".gdpr-modal .gdpr-modal__box-top-sx img[src*=\".ciaopeople.it/\"]",".gdpr-modal .gdpr-modal__box",".gdpr-modal__box-top-dx > button","section[role=\"alert\"]:has(button[aria-label=\"close cookie message\"])","section[role=\"alert\"] button[aria-label=\"close cookie message\"]","#ccc-module,#ccc-overlay,#ccc","#ccc-module,#ccc-notify","#ccc",".ccc-reject-button","#ccc-notify .ccc-notify-buttons .ccc-notify-button:not(.ccc-accept-button):not(.ccc-reject-button)","#ccc-module","#ccc-dismiss-button","#ccc-close",".cc-individual-cookie-settings",".cc-individual-cookie-settings #cookie-settings-reject-all","ckies_cookielaw","#cksModal","#cksModal #cks .cksButtons","#cksModal #cks","#cks .cksLink[onclick*=\"setCksPrefs('0')\"]","CookiePrefs=0","#cl-consent","#cl-consent [data-role=\"b_options\"]",".cl-consent-popup.cl-consent-visible [data-role=\"alloff\"]","[data-role=\"b_save\"]","__lxG__consent__v2_daisybit=",".consent-modal[role=dialog]","#consent_reject","#manage_cookie_preferences","#cookie_consent_preferences input:checked","#consent_save","ctc_rejected=1","#cookie-notice:has(.cookie-notice-close[onclick^='closeCookieNotice'])","#cookie-notice .cookie-notice-close[onclick^='closeCookieNotice']","#cookieAlert.cookie-alert-overlay","#cookieAlert.cookie-alert-overlay #saveCookieSettings","#cookieAlert.cookie-alert-overlay.show","#cookieAlert #changeCookieSettings","#cookieAlert .cookie-category-switcher:checked:not([data-category=\"necessary\"])","#cookieAlert #saveCookieSettings","%22marketing%22:false","#cookieAlert.cookie-alert-overlay #cookieAccept",".cf_modal_container","#cm-wrapper:has(#cm-selectSpecific)","#cookie-consent:has(#cm-selectSpecific)","#cm-selectSpecific","#cm-selectAllCheckboxes","#cm-openSettings",".cmCat-checkboxes:checked:not(:disabled)","#cb-cookie-warning #cb-cookie-warning__button--decline","#cb-cookie-warning","app-cookie-consent[data-component=\"site-base\"]","app-cookie-consent[data-component=\"site-base\"] .cookie-buttons .cookie-refuse","app-cookie-consent[data-component=\"site-base\"] .cookie-buttons","app-cookie-consent[data-component=\"site-base\"] .cookie-refuse","#cookiesConsentBanner","#cookiesParametersModal","#cookiesConsentBanner .refuse-all-cookies","#cookiesParametersModal .refuse-all-cookies","cookiesConsentDone=true","%22performanceCookies%22:false","#coki61 .cok_but1","#coki61","coki61=2","#cu-privacy-notice","#cu-privacy-notice .cu-privacy-notice-close","com-consent-layer","#cmplz-cookiebanner-container","#cmplz-cookiebanner-container .cmplz-cookiebanner",".cmplz-cookiebanner .cmplz-deny","cmplz_banner-status=dismissed",".cc-type-categories[aria-describedby=\"cookieconsent:desc\"]",".cc-type-categories[aria-describedby=\"cookieconsent:desc\"] .cc-dismiss",".cc-dismiss",".cc-type-categories input[type=checkbox]:not([disabled]):checked",".cc-save",".cc-type-info[aria-describedby=\"cookieconsent:desc\"]",".cc-type-info[aria-describedby=\"cookieconsent:desc\"]:not(.cc-invisible) .cc-compliance .cc-btn",".cc-type-info[aria-describedby=\"cookieconsent:desc\"] .cc-compliance .cc-btn",".cc-deny","[aria-describedby=\"cookieconsent:desc\"]",".cc-blockingScreen","[aria-describedby=\"cookieconsent:desc\"].cc-type-opt-out","[aria-describedby=\"cookieconsent:desc\"].cc-type-opt-out:not(.cc-invisible)",".cmp-pref-link",".cmp-body .cmp-save-btn",".cmp-body [id*=rejectAll]",".cc-type-opt-in[aria-describedby=\"cookieconsent:desc\"]",".cc-type-opt-in[aria-describedby=\"cookieconsent:desc\"]:not(.cc-invisible)",".cc-settings",".cc-settings-view",".cc-settings-view input[type=checkbox]:not([disabled]):checked",".cc-settings-view .cc-btn-accept-selected",".cc-type-opt-in[aria-describedby=\"cookieconsent:desc\"].cc-invisible","#cookie-banner.cookie-banner","#cookie-consent","#cookie-button-settings-accept","#cookie_consent_Necessary","#cookie-button-settings","#cookie_consent_Product:checked, #cookie_consent_Marketing:checked","#cookieDisclaimer","#cookieDisclaimer #_com_comundus_cookies_CookieBanner_cookieConsentForm","#cookieDisclaimer #showCookieSettingsBtn","#_com_comundus_cookies_CookieBanner_updateCookieConsentBtn","#cookieDisclaimer input.banner-group-consent:not(.disabled):checked + label",".cookie-consent-card:has([data-cy=cookie-customize])",".cookie-consent-card [data-cy=cookie-customize]","#cookie-preferences-dialog [data-cy=cookie-save-preferences]","#cookie-preferences-dialog button[role=switch][aria-checked=true]:not([aria-disabled=true])","_cookieConsent=%7B%22analytics%22%3Afalse%2C%22marketing%22%3Afalse",".cookiebanner:has(> #cookieform .chooseCookies)",".diffusion_layer:has(#cookieform)",".cookiebanner #cookieform .chooseCookies",".cookiebanner [onclick^='sendForm(0']",".cookiebanner .chooseCookies input[type='checkbox']:checked:not([onclick])",".cookiebanner [onclick^='sendForm(1']",".consent-backdrop > .consent[role=dialog][aria-labelledby=consent-title]",".consent-backdrop > .consent[role=dialog][aria-labelledby=consent-title] .consent__actions .consent__action--secondary",".consent-backdrop .consent__groups input[type=checkbox]:checked:not(:disabled)",".consent-backdrop .consent__actions .consent__action--secondary","consent_","._flo-consent-root","._flo-consent-root ._flo-consent-modal-contextual ._flo-consent-button--accept-selected","._flo-consent-root ._flo-consent-modal:not(._flo-consent-modal-contextual)","._flo-consent-modal:not(._flo-consent-modal-contextual) ._flo-consent-button--reject","._flo-consent-button--settings","._flo-consent-modal-contextual ._flo-consent-button--accept-selected","._flo-consent-modal-contextual ._flo-consent-checkbox:checked:not(._flo-consent-checkbox--necessary)","._flo-consent-root._flo-consent-hide",".consent-studio .cookie-banner",".consent-studio .consent-banner",".consent-studio [cs-role=consent-banner]",".consent-studio [cs-role=consent-banner] [data-cs-button=reject_all]",".consent-studio [cs-role=consent-banner] [cs-consent=reject]",".consent-studio [cs-role=consent-banner] .cookie-banner__switch[aria-checked=true]:not([aria-disabled=true])",".consent-studio [cs-role=consent-banner] [data-cs-button=save]","consent-studio__storage=[%22functional%22]","#consentaur-banner","#consentaur-banner .consentaur-btn-reject","%22marketing%22%3Afalse",".cs-info-bar[class*=\"cs-public-cookie-\"] .cs_action_btn[data-cs_action=\"allow_all\"]",".cs-info-bar .cs_action_btn[data-cs_action=\"disable_all\"]",".cs-info-bar .options_btn",".cs_settings_popup [data-cs_action=\"cs_confirm\"]",".cs_settings_popup input.cs_script_action:checked:not(:disabled)","cs_viewed_cookie_policy=","#ncmp__tool .ncmp__banner","#ncmp__tool .ncmp__banner.ncmp__active","ncmp=","csm-cookie-consent","#cookie-information-template-wrapper","#cookie-information-template-wrapper :is(#coiOverlay, #ccb-coiOverlay, #coiConsentBanner, #CcpaWrapper)","#CcpaWrapper","CookieInformationConsent=",".cookie.cookie--open",".cookie .cookie__settings .cookie__save-settings",".cookie .cookie__open-settings",".cookie.cookie--open .cookie__open-settings",".cookie .cookie__settings .cookie__decline-all",".cookie .cookie__settings input.switch-toggler__checkbox:checked:not(:disabled)",".cookie-consent:has(> .cookie-text + .cookie-agree:last-child)",".cookie-consent > .cookie-text + .cookie-agree:last-child","cookie-banner-element#ckb","#cookie-bar","#cookie-bar-prompt","#cookie-bar > #cookie-bar-button","#cookie-bar-prompt #cookiebar-save-customized","#cookie-bar-button-customize","#cookiebar-save-customized","#cookiebar-tracking:checked","#cookiebar-tracking","#cookiebar-third-party:checked","#cookiebar-third-party","cookiebar=CookieCustomized","cookiebar-tracking=false","#cookie-bar .cookie-bar-frame #decline","#cookie-bar .cookie-bar-frame","cookies-state=decline","xpath///div[contains(@class,'cookie-box__in')]//*[contains(concat(' ',normalize-space(@class),' '),' cookie-box__btn ')][normalize-space()='OK' or normalize-space()='ＯＫ' or normalize-space()='確認しました' or normalize-space()='閉じる']",".cookie-box__in.js-load--on:not(.js-load)",".cookie-container:has(#cookie-button-basic)",".cookie-container #cookie-button-basic",".cookie-container.visible #cookie-button-basic","[data-cookie-consent-root] [data-cookie-consent-banner]","[data-cookie-consent-root] [data-cookie-consent-banner] [data-cookie-consent-open-manage]","[data-cookie-consent-root] [data-cookie-consent-open-manage]","[data-cookie-consent-root] [data-cookie-consent-save]","[data-cookie-consent-root] input[data-cookie-consent-analytics]:checked","[data-cookie-consent-root] input[data-cookie-consent-analytics]","[data-cookie-consent-root] input[data-cookie-consent-marketing]:checked","[data-cookie-consent-root] input[data-cookie-consent-marketing]","%22analytics%22%3A0%2C%22marketing%22%3A0",".spicy-consent-wrapper",".spicy-consent-bar",".js-decline-all-cookies",".cookie-disclaimer:has(> .cookie-close.accept-cookie)",".cookie-disclaimer > .cookie-close.accept-cookie",".cookie-disclaimer","section.cookie-info","section.cookie-info .js-cookie-info__decline","section.cookie-info.is-visible:not(.is-hidden)","accepted-cookies=functional","accepted-cookies=functional%2C","#cookie-law-info-bar, #cookie-law-bg, .cli-popupbar-overlay","#cookie-law-info-bar","cookielawinfo-checkbox-non-necessary=yes","#cookie_note","#cookie_note :is(.cookie_accept, #cookie_accept)","#cookie_note :is([class*=\"cookie_reject\"], [id*=\"cookie_reject\"], [class*=\"cookie_decline\"], [id*=\"cookie_decline\"], [class*=\"cookie_deny\"], [id*=\"cookie_deny\"], [class*=\"cookie_refuse\"], [id*=\"cookie_refuse\"])","#cookie-notice:has(#cookie-notice-accept.cookie-notice__accept--custom)","#cookie-notice #cookie-notice-accept.cookie-notice__accept--custom","#cookie-notice #cookie-notice-reject","#cookie-notice input[type=checkbox]:not(#cookie-checkbox-mandatory, [data-is-mandatory], :disabled):checked","#cookie-notice #cookie-notice-accept",".cookie-notice-container:has(.cookie-notice-box #cookie-notice-ok-button)",".cookie-notice-container .cookie-notice-box #cookie-notice-ok-button",".cookie-notice-container .cookie-notice-box:has(#cookie-notice-ok-button)","#cookie-popup","#cookie-popup #close-cookies","#cookie-popup #view-all","#cookie-popup:not([class*=\"invisible\"]) #close-cookies","#cookie-popup[class*=\"invisible\"]","acceptedAnalytics=granted","#cookie-popup:has([onclick*=\"cookieNo()\"])","#cookie-popup [onclick*=\"cookieNo()\"]","#cookie-popup:has([onclick*=\"cookieOk()\"]):not(:has([onclick*=\"cookieNo()\"]))","#cookie-popup:not(:has([onclick*=\"cookieNo()\"])) [onclick*=\"cookieOk()\"]","form.cookie-pref-form .cookie-bar","form.cookie-pref-form .cookie-bar .cookie-bar--action","form.cookie-pref-form .cookie-bar .cookie-bar--reject","form.cookie-pref-form .show-cookie-pref","form.cookie-pref-form .cookie-pref-save","form.cookie-pref-form .cookie-pref-overlay input[type=checkbox]:checked:not(:disabled)","#cookiescript_injected",".cookiescript_banner_container [role=dialog]","#cookiescript_injected, .cookiescript_banner_container","#cookiescript_injected, .cookiescript_banner_container [role=dialog]","#cookiescript_reject","#cookiescript_manage",".cookiescript_fsd_main, #cookiescript_save",".cookiescript_fsd_main","#cookiescript_save","#cookiescript_injected input.cookiescript_checkbox_input:checked:not(:disabled), .cookiescript_banner_container input.cokiescript_checkbox:checked:not(:disabled)","#cookiescript_close, .cookiescript_close_btn",".cookie-use-notice",".cookie-use-notice #decline-cookie","-cookie=deny","#cookieAcceptBar.cookieAcceptBar","#cbPopupWrap.cb-popup--open","#cbPopupWrap #cbRefuseTrigger","cbDataAccepted=1","cookiecode-banner","script[src*=\"cdn.cookiecode.nl/dist/\"]","#cc--main","#cc_div:has(#s-cnt)","#cc--main, #cc_div #s-cnt","html.show--consent #cm, html.show--settings #s-cnt","#s-all-bn","#s-rall-bn","#c-s-bn","#s-bl input.c-tgl:checked:not(:disabled)","#s-sv-bn","cc_cookie=","#cc_div","#cc_div #cm_btns","html.show--consent #cc_div #cm, html.lb-show-cookie-consent #cc_div #cm","#cm_secondary_btn","html.show--settings, html.lb-show-cookie-settings","#cs_blocks input.c_toggle:checked:not(:disabled)","#cs_save__btn","lb_csc=","#cc-main","#cc-main .cm-wrapper",".cm__btn[data-role=necessary]",".cm__btn[data-role=show]","#cc-main .pm__btn","#cc-main .pm__btn[data-role=necessary]","#cc-main .pm input.section__toggle:not([data-category]):not(:disabled):checked","#cc-main .pm__btn[data-role=save]",".cc-cookies",".cc-cookies .cc-cookie-accept",".cc-cookies:not(#cookies_declinedbar) .cc-cookie-accept",".cc-cookies .cc-cookie-decline","#cookiefirst-root,.cookiefirst-root,[aria-labelledby=cookie-preference-panel-title]","#cookiefirst-root,.cookiefirst-root","#cookiefirst-root button[data-cookiefirst-action],.cookiefirst-root button[data-cookiefirst-action],#btnAcceptAllCookies,#btnRejectAllCookies,#btnAdjustSettings,[aria-labelledby=cookie-preference-panel-title] button","button[data-cookiefirst-action=reject]","#btnRejectAllCookies","button[data-cookiefirst-action=adjust]","[data-cookiefirst-widget=modal]","button[data-cookiefirst-action=save]",".ch2-container",".ch2-dialog",".ch2-open-settings-btn, .ch2-open-personal-data-btn",".ch2-settings",".ch2-deny-all-btn",".ch2-settings input[type=checkbox]:not([disabled]):checked",".ch2-save-settings-btn","cookiehub=",".cookieinfo",".cookieinfo .cookieinfo-close",".cookieinfo-close",".JSWrapper:has(#cookieInfoZamknij)","#cookieInfoZamknij","js_on=1",".cookiejs-banner-wrapper",".cookiejs-banner-wrapper:not(.modal)",".cookiejs-banner-wrapper button.cookiejs-button",".cookiejs-banner-wrapper #reject-cookies-btn","analytics_cookies=false",".cookiejs-banner-wrapper.modal",".cookiejs-banner-wrapper .cookiejs-banner-text",".cookiejs-banner-wrapper .cookiejs-banner-li:nth-of-type(2) button","cookiejs_preferences","#cookie-legit-notice-container .cookie-legit-notice","#cookie-legit-notice-container.notice .cookie-legit-notice","#cookie-legit-notice-container .cookie-legit-deny-btn","#cookie-legit-notice-container .cookie-legit-pref-btn","#cookie-legit-notice-container .cookie-legit-save-pref-btn","#cookie-legit-notice-container input[name=cl_tracking]:checked","#cookie-legit-notice-container input[name=cl_marketing]:checked","cl_tracking=false","cl_marketing=false","#cookieman-modal","#cookieman-modal [data-cookieman-save]","#cookieman-modal [data-cookieman-accept-none]","#cookieman-modal [aria-controls=\"cookieman-settings\"]","#cookieman-modal [data-cookieman-form]","#cookieman-modal [data-cookieman-form] input[type=\"checkbox\"]:checked:not(:disabled)","#cookieman-modal [data-cookieman-save]:not([data-cookieman-accept-all]):not([data-cookieman-accept-none])","CookieConsent=","#cp-overlay","#cp-overlay #cp-no a","cookiepermission=no","#eksCookiePrompt","#eksCookiePrompt .cpDontAcceptBtn","#eksCookieNo","cookieOptOut=n","#CookieReportsBanner","#CookieReportsOverlay","#CookieReportsPanel #CookieReportsBanner",".modal-cacsp-position",".modal-cacsp-backdrop",".modal-cacsp-position .modal-cacsp-box-info",".modal-cacsp-box-info.modal-cacsp-box-show",".modal-cacsp-box-info .modal-cacsp-btn-refuse",".modal-cacsp-box-info .modal-cacsp-btn-settings",".modal-cacsp-box-settings.modal-cacsp-box-show .modal-cacsp-btn-save","cookies_and_content_security_policy=[]",".js-cookies-notification",".js-cookies-notification .js-cookies-confirm",".js-cookies-notification._active",".js-cookies-notification._active .js-cookies-confirm","cookies_notification=1",".cookies-tip-v1-consent-container",".cookies-tip-v1-consent-container [data-cky-tag=close-button]","#cookiesBanner:has(#cookiesBannerPreference)","#cookiesBanner #cookiesBannerPreference","#cookiesBanner:not(.cookiesBannerHide) #cookiesBannerBox","#cookiesBannerInfos button[onclick^='cookieSettingsShow']","#cookiesBannerPreference","#cookiesBannerChoices input:checked:not(:disabled)","#cookiesBannerPreference button[onclick^='submitCookies()']","#cookiesBanner.cookiesBannerHide","\"tracking\":false","#cookiesck","#cookiesck_overlay","#cookiesck #cookiesck_decline","#cookiesck_decline","#cookiesInfo #closeCookies","#cookiesInfo",".cookiesjsr-banner.active",".cookiesjsr-banner",".cookiesjsr-banner.active .denyAll",".cookiesjsr-banner.active .cookiesjsr-settings",".cookiesjsr-layer",".cookiesjsr-layer .denyAll",".cookiesjsr-layer .cookiesjsr-switch.active input",".cookiesjsr-layer .save","#cookiesModal .modal-footer #cookiesModalAcceptSelected","#cookiesModal input[name=\"cookies_google\"]","#cookiesModal .modal-dialog","#cookiesModal input[name=\"cookies_google\"]:checked","#cookiesModal #cookiesModalAcceptSelected","cookiePolicy=sessions","cookiePolicy=sessions%2Cgoogle","#cookiesplus-modal-container","#cookiesplus-overlay","#cookiesplus-modal #cookiesplus-form","#cookiesplus-modal","#cookiesplus-modal .cookiesplus-reject","#cookiesplus-modal .cookiesplus-more-information","#cookiesplus-modal .cookiesplus-save","C_P_DISPLAY_MODAL%22%3Afalse","#CookieConsent dialog.cookie-popup","#CookieConsent dialog.cookie-popup #cc-b-custom","#CookieConsent .actions input[type=checkbox]:checked","#CookieConsent #cc-b-custom",".cky-overlay,.cky-consent-container",".cky-consent-container",".cky-consent-container [data-cky-tag=reject-button]",".cky-consent-container [data-cky-tag=donotsell-button]",".cky-modal [data-cky-tag=optout-option-toggle]",".cky-modal [data-cky-tag=optout-option-toggle]:not(:checked)",".cky-modal [data-cky-tag=optout-confirm-button]",".cky-modal [data-cky-tag=optout-success]",".cky-modal [data-cky-tag=optout-close]",".cky-consent-container [data-cky-tag=settings-button]",".cky-modal-open input[type=checkbox],.cky-consent-bar-expand input[type=checkbox],.cky-modal-open [data-cky-tag=detail-save-button],.cky-consent-bar-expand [data-cky-tag=detail-save-button]",".cky-modal-open input[type=checkbox]:checked,.cky-consent-bar-expand input[type=checkbox]:checked",".cky-modal [data-cky-tag=detail-save-button],.cky-consent-bar-expand [data-cky-tag=detail-save-button]",".cky-consent-container,.cky-overlay,.cky-consent-bar-expand","advertisement:no","#cky-consent.cky-consent-bar","#cky-consent #cky-btn-reject","#cky-consent #cky-btn-settings","#cky-btn-custom-accept","input[id^=cky-checkbox-category]:checked:not(:disabled)","cky-action=yes","cky-consent=no","cookieyes-analytics=no",".elementor-popup-modal:has(.cookiez-footer)",".cookiez-footer [data-cookiez-action]",".cookiez-footer [data-cookiez-action=\"deny-all\"]","%22analytics%22%3Afalse","dialog:has(#cookie-banner-2025-form)","#cookie-banner-2025-form","button[form=\"cookie-banner-2025-form\"][name=\"accept_cookie\"]","button[form=\"cookie-banner-2025-form\"][name=\"accept_cookie\"][value=\"selection\"]",".c-cookie-banner.c-custom-sheet","[id^=\"monetate_selectorHTML\"] > .gdprCookieBanner",".c-cookie-banner.c-custom-sheet .c-cookie-banner__close-button","[id^=\"monetate_selectorHTML\"] > .gdprCookieBanner .gdprCookieBannerCloseBtn",".c-cookie-banner.c-custom-sheet, [id^=\"monetate_selectorHTML\"] > .gdprCookieBanner",".cookiealert",".configurecookies",".confirmcookies","#gdprMessage button.gdpr-review","[id^=div-transcend-cookie]","#gdprMessage","#btn-transcend-cookie-confirm, #btn-transcend-save","#analyticsNo:not(:checked), #functionalNo:not(:checked), #targetingNo:not(:checked)","#analyticsCookieCheckbox:checked, #preferenceCookieCheckbox:checked","#elc-cookie-consent","#elc-cookie-consent #elc-cookie-consent-form","#elc-cookie-consent:not(.elc-hidden) #elc-cookie-consent-form","#elc-cookie-consent-form input[type=checkbox][name^=\"group-\"]:checked:not([disabled]):not([name$=\"-necessary\"])","#elc-accept-link","#elc-detail-link","#elc-save-link, #elc-accept-link","#elc-save-link","#elc-cookie-consent.elc-hidden","#ct-ultimate-gdpr-cookie-popup","#ct_ultimate-gdpr-cookie-reject a,#ct-ultimate-gdpr-cookie-reject","#ct-ultimate-gdpr-cookie-change-settings","#ct-ultimate-gdpr-cookie-modal-slider-form input[type=radio][value=\"1\"], #ct-ultimate-gdpr-cookie-modal-slider-form input[type=radio][value=\"2\"], .ct-ultimate-gdpr-cookie-modal-single input[type=radio][value=\"1\"]","#ct-ultimate-gdpr-cookie-modal-body .save","ct-ultimate-gdpr-cookie=","#cookiebar","#cookiebar .cookiebar-content","#cwarn-box","#cwarn-box #cwarn-button",".cookies-consent:has(.cookies-consent-accept-needed)",".cookies-consent .cookies-consent-accept-needed",".cookies-consent .cookies-inner","cookiesConsentAllowedServices=","]},{\"type\":",".cookie-consent-banner:has(#FormCookieConsentAll)",".cookie-consent-banner #FormCookieConsentAll",".cookie-consent-banner .btn-cookie-consent-settings",".modal-cookie-consent .btn-cookie-consent-modal-disallow-all",".cookie-consent-banner",".cookie-notice.js-cookie-modal",".cookie-notice.js-cookie-modal .js-accept-minimal-cookies","acceptCookiePolicy-marketing=false","div[class*=\"CookiePopup__desktopContainer\"]:has(div[class*=\"CookiePopup\"])","div[class*=\"CookiePopup__desktopContainer\"]","#CookiePolicy","#CookiePolicy #cookie-policy-accept-button","#CookiePolicy .cookie-policy-consents-area input[type=checkbox]:checked:not(:disabled)","DDCookiePolicy-consent-tracking=false","[data-module=cookie-consent-banner]","[data-module=cookie-consent-banner] #button-accept-necessary[data-consent-set]","[data-module=cookie-consent-banner] .cookie-consent-banner","[data-module=cookie-consent-banner] #button-accept-necessary","dbconsent=0.1.",".dg-consent-banner","datagrail_consent","#datasign_cmp__host","#cookieconsent.cookie-overlay .cookie-buttons #cookie-deny","#cookieconsent.cookie-overlay[style*=\"visibility: visible\"] #cookie-deny","#cookieconsent.cookie-overlay #cookie-deny","CLC_GDPR=AB%3A","#cookie-notice","#cookie-notice :is(#cn-refuse-cookie, #cn-close-notice)","#cookie-notice.cookie-notice-visible #cn-notice-buttons","#cookie-notice #cn-refuse-cookie","#cookie-notice #cn-close-notice","#cookie-notice .cookie-notice-container","cookie_notice_accepted=false","#didomi-popup,.didomi-popup-container,.didomi-popup-notice,.didomi-consent-popup-preferences,#didomi-notice,.didomi-popup-backdrop,.didomi-screen-medium","#didomi-host","#didomi-popup, #didomi-notice, .didomi-popup-notice, .didomi-notice-banner, #didomi-host:not([aria-hidden=\"true\"]):not(:empty)","xpath///button[@id='didomi-notice-disagree-button'][contains(., '€') or contains(., '£') or contains(., '$') or contains(., 'uscri') or contains(., 'ubscri') or contains(., 'bonn') or contains(., 'bbon')]","#didomi-notice-disagree-button,.didomi-continue-without-agreeing","#acceptationCMPWall","#didomi-notice-learn-more-button","#btn-toggle-disagree","#diffuse-cookie-notice","#diffuse-cookie-notice .dcn-bar","#diffuse-cookie-notice .dcn-bar .diffuseCookieDenyAll","#diffuse-cookie-notice .dcn-bar .diffuseCookieSettings","#diffuse-cookie-notice .dcn-modal","#diffuse-cookie-notice .dcn-modal .dcn-cbl-on:not(.dcn-cbl-locked)","#diffuse-cookie-notice .dcn-modal .diffuseCookieAcceptSelection","%3Atrue","dnt-cookies","CONSENT=OFF","#cc_modal_dialog","#cc_modal_window","#cc_section_quick_info #cc_accept_all_cookies","#cc_reject_all_cookies","#cc_manage_cookies","#cc_reject_all","#cc_save_preferences","#cc_section_quick_info","cookie_consent=","script[src*=\"/style/dlibra/\"]",".cookies > p > button.cookies__button","AcceptCookie=true","[data-project=\"mol-fe-cmp\"]","[data-project=\"mol-fe-cmp\"] [class*=footer]","[data-project=\"mol-fe-cmp\"] button[class*=basic]","[data-project=\"mol-fe-cmp\"] div[class*=\"tabContent\"]","[data-project=\"mol-fe-cmp\"] div[class*=\"toggle\"][class*=\"enabled\"]","#mol-ads-cmp-iframe, div.mol-ads-cmp > form > div","div.mol-ads-cmp > form > div","div.mol-ads-ccpa--message > u > a",".mol-ads-cmp--modal-dialog","a.mol-ads-cmp-footer-privacy","button.mol-ads-cmp--btn-secondary","#eufemia-portal-root .cookie-popup",".cookie-popup #cookie-popup-strictlyNecessary","consentData=sn","#pg-shadow-host-dom",".cmp-popup_popup",".cmp-app_gdpr",".cmp-popup_popup .cmp-intro_rejectAll",".cmp-popup_popup .cmp-details_rejectAll","lpubconsent=","#rgpd-popup","#rgpd-custom-popup","#rgpd-popup #rgpd-continue-without-accepting","#rgpd-continue-without-accepting","consentLevel=none","#drupalorg-crosssite-gdpr",".no","#d-notification-bar[data-rule-type=\"notification\"]:not([data-rule])","#d-notification-bar[data-rule-type=\"notification\"]:not([data-rule]) .notification-dismiss",".showing-message--shown > #d-notification-bar[data-rule-type=\"notification\"][data-visible]:not([data-rule])",".showing-message--shown > #d-notification-bar:not([data-rule]) .notification-dismiss",".showing-message--shown > #d-notification-bar:not([data-rule])","#cookiemodal","#cookiemodal #cookie-accepted-form","#cookiemodal #cookie-change-desc","#cookiemodal .cookie-form input[type=checkbox]:checked:not(:disabled)","analytics_storage=false","ad_storage=false",".cookieconsent form .hidden_accept_all",".cookieconsent:not(.hidden) form input[type=submit]","#cookie-consent-deny",".cookieconsent form button.button--textual, #cookie-consent-button",".cookieconsent .hidden_accept_all[value=no]","#cookie_category_marketing:checked","#cookie_category_marketing",".cookieconsent form input[type=submit]","cookie_category_marketing=on","#eagerly-tools-cookie","#eagerly-tools-cookie-overlay","#eagerly-tools-cookie.active .cookie-fb-content","#eagerly-tools-cookie .cookie-fb-scroller input[type=checkbox]:checked:not(:disabled)","#eagerly-tools-cookie .cookie-fb-bottom :is(.js-btn-ok, .btn-ok)","#easycookieinfo","#cookieBox .block-cookie-consent","#cookieBox #consentButton.block-cookie-consent--btn","#cookieBox","#econda-pp2-banner","#econda-pp2-banner-modal","#econda-pp2-banner, #econda-pp2-banner-modal","#econda-pp2-banner-reject-all-channels-button","econda.privacy.protection={\"profile\":{\"state\":\"DENY\"","#emCookieWrapper","#emCookieWrapper #emCookieBanner","#emCookieBanner","#emCookieBtnConfigure","#emCookieTool #emCookieBtnRejectAll","#emCookieFrame","EducaMadrid_LSSI_Cookies=0",".cookieNoticeWrapper",".cookieNoticeWrapper #cookieConsentFormAccept input[name^='ee:cookies_']",".cookieNoticeWrapper #cookieConsentFormAccept",".cookieNoticeWrapper #cookieConsentFormDecline button",".cookieNoticeWrapper #cookieConsentFormAccept button","div[role='dialog'][aria-modal='true']:has([data-qa='accept-all-button'])","[data-qa='accept-all-button']","[data-qa='reject-non-essential-button']","#ensNotifyBanner",".ensModal","#ensNotifyBanner[style*=block]","#ensModalWrapper[style*=block]","#ensNotifyBanner #ensRejectAll,#ensNotifyBanner #ensRejectAllConsent,#ensNotifyBanner #rejectAll,#ensNotifyBanner #ensRejectBanner,#ensNotifyBanner .rejectAll,#ensNotifyBanner #bannerRejectButton,#ensNotifyBanner #ensRejectAds,#ensNotifyBanner #btn-accept-essential-cookies","#ensOpenModal,#modalOpenButton,#bannerOpenModal",".ensCheckbox:checked:not(:disabled)","#ensSave,#modalSaveButton,#bannerSave","#ensCloseBanner","#ez-cookie-notification","#ez-cookie-notification__decline","#notificationManagerLink","#ez-reject-modal","cookies-marketing=false","epaas-consent-drawer-shell","%22advertising%22%3A0","#emgCookieConsentOverlay","#emgCookieConsentInitialPopup","#emgCookieConsentInitialPopup button.minimal","#footer-cookies","#footer-cookies [ng-click='closeCookiesAlert()']","%22stats%22%3Afalse%2C%22ads%22%3Afalse","#cookiebar[data-cookie-name=\"eset_cookie-bar\"]","#cookiebar[data-cookie-name=\"eset_cookie-bar\"] #cc-accept","#cookiebar #cc-decline","#cookiebar #cc-manage","#cookiebar #cc-accept2","#cookiebar .cc-category input[type=checkbox]:checked:not(:disabled)","\"marketing\":0","#et-consent-overlay","#et-consent-overlay-bg","#et-consent-overlay button[data-editor=buttonDeny]","et_allow_cookies=0","#gdpr-single-choice-overlay","#gdpr-privacy-settings","button[data-gdpr-open-full-settings]",".gdpr-overlay-body input",".pea_cook_wrapper,.pea_cook_more_info_popover",".pea_cook_wrapper","euCookie","body.eu-cookie-compliance-popup-open",".eu-cookie-compliance-banner .decline-button, .eu-cookie-compliance-banner .accept-necessary, .eu-cookie-compliance-save-preferences-button","cookie-agreed=2","#sliding-popup .popup-content.info:not(.eu-cookie-compliance-content) #popup-buttons .agree-button","#sliding-popup .decline-button","#sliding-popup .popup-content.info","#sliding-popup",".eupopup-container",".eupopup-container > .eupopup-closebutton","#ez-cookie-dialog-wrapper","#ez-manage-settings","#ez-cookie-dialog input[type=checkbox]","#ez-cookie-dialog input[type=checkbox]:checked","#ez-save-settings","ez-consent-tcf","[data-controller=\"cookie-message\"]","[data-controller=\"cookie-message\"] [data-level=\"minimal\"]","cookies=nok","cookies=minimal",".aspire-banner.marketing-cookies-banner","[data-trk-id=\"reject-marketing-cookies\"]","mktck=false","#fast-cmp-root","iframe#fast-cmp-iframe","fastCMP-","iframe.ck_if","iframe.ck_if[title='Cookie center']","html.ck_panel iframe.ck_if[style*='visibility: visible']","html.ck_panel iframe.ck_if",".cookies-container:has(.accept-necessary-only-btn)",".cookies-container .cookies-banner-non-essential .accept-necessary-only-btn",".cookies-container",".cookies-container .accept-necessary-only-btn",".cookies-container .accept-hide-message-btn",".cookies-accepted-container #closeStatusPopUp","_website_cookie_essentialCookies=essentialCookies","_website_cookie_usageCookies=","astro-island[component-url*=\"CookiesBanner\"] .cookies","astro-island[component-url*=\"CookiesBanner\"] .cookies button.cookies__buttons--settings","astro-island[component-url*=\"CookiesBanner\"] .cookies input[name=\"targeting\"]:checked","astro-island[component-url*=\"CookiesBanner\"] .cookies input[name=\"targeting\"]","astro-island[component-url*=\"CookiesBanner\"] .cookies button.cookies__buttons--accept","cookiesPreferences=[%22necessary%22]","#cookie-advice.fv-cookie-advice","#cookie-advice .fv-cookie-advice__message a:not([href]), #cookie-advice .fv-cookie-advice__message button",".fv-cookies-management",":is(fv-cookies-management-sheet, .modal-content):has(.fv-cookies-management) button[class*=\"--primary\"]","fever_cookies_configuration","#fides-overlay, #fides-overlay-wrapper","#fides-overlay-wrapper #fides-banner","#fides-overlay-wrapper .fides-banner-hidden",".fides-banner-button","#fides-banner .fides-reject-all-button",".fides-banner:not(.fides-banner-hidden) .fides-reject-all-button","#fides-banner .fides-manage-preferences-button",".fides-modal-content .fides-reject-all-button",".js-cookie-consent:has(.cookie-consent__accept-essential)",".js-cookie-consent .cookie-consent__accept-essential","[fs-consent-element=banner]","[fs-consent-element=banner] [fs-consent-element=allow]","[fs-consent-element=banner] [fs-consent-element=deny]","[fs-consent-element=banner], [fs-consent-element=root]","#first-visit.first-visit","#first-visit.first-visit a.js-first",".fp-cookie-modal",".fp-cookie-modal .cookie-essentials",".fp-cookie-modal a.cookie-essentials","cookie_consent=essentials",".flatsome-cookies",".flatsome-cookies--active .flatsome-cookies__accept-btn",".flatsome-cookies--active","[class*=\"_cookieconsent-banner--open_\"]","[class*=\"_cookieconsent-banner_\"] [class*=\"_cookieconsent__button-container_\"]","[class*=\"_cookieconsent-banner--open_\"] [class*=\"_cookieconsent--initial_\"]","[class*=\"_cookieconsent--initial_\"] [class*=\"_cookieconsent__button-container_\"] > button:nth-child(2)","%22analyticsConsent%22%3Afalse%2C%22thirdPartyConsent%22%3Afalse%2C%22surveyConsent%22%3Afalse","cookie-bar:not([hidden]) [data-action='decline-policy']","cookie-bar [data-action='decline-policy']","cookie-bar:not([hidden])",".dse-cookie-disclaimer",".dse-cookie-disclaimer .cta-decline-cookies",".dse-cookie-disclaimer.cookie-visible:not(.cookie-hidden) .cta-decline-cookies",".dse-cookie-disclaimer.cookie-hidden","%22targeting%22%3Afalse",".fc-consent-root,.fc-dialog-container,.fc-dialog-overlay,.fc-dialog-content",".fc-consent-root",".fc-dialog-container",".fc-cta-do-not-consent,.fc-cta-manage-options",".fc-li-only-placeholder",".fc-preference-consent:checked,.fc-preference-legitimate-interest:checked",".fc-confirm-choices",".fd-consent-main:has(#fd-unCheckAll)",".fd-consent-main #fd-unCheckAll","fdConsentMarketing=false","fdConsentAnalytics=false","[class*=\"gcb-modal-overlay\"]","[data-gcb-modal-show-prefs]","[data-gcb-modal-save]","gcbcl=a3|m3",".cookiebanner1","script[src*='consent.gameforge.com/']",".cookiebanner1 .cookiebanner4 > button.cookiebanner6",".cookiebanner1 .cookiebanner2",".cookiebanner1 .cookiebanner11",".cookiebanner1 .cookiebanner11 > button:last-child","gf-cookie-consent-","=|0|","html[lang^=\"ja\"] #gdpr:has(> button:only-of-type)","html[lang^=\"ja\"] #gdpr > button:only-of-type","#__pb-cookie","#__pb #__pb-cookie","#__pb-cookie.display","#__pb-cookie .__pb-cookie_button_only_necessary","#__pb-cookie .__pb-cookie_button_settings","#__pb-settings","#__pb-settings input.form-check-input:checked","#__pb-settings .__pb-cookie_button_accept","#cookieConsentWidgetDiv .cookie-banner","#cookieConsentWidgetDiv #banner-cookie-consent-reject-all","#banner-cookie-consent-reject-all","g4m_cookie_consent=CONSENT_ESSENTIAL","[data-test-id=\"cookie-banner-body\"]","cookie-banner [data-test-id=\"cookie-banner-body\"] [data-test-id=\"reject-button\"]","[data-test-id=\"cookie-banner-body\"] [data-test-id=\"reject-button\"]","gov-core-cookies .cl-cookies","gov-core-cookies .cl-cookies__bar","gov-core-cookies .cl-cookies__bar gov-core-button:first-of-type button","ngb-modal-window .modal-footer gov-core-button button","gen_consent=",".cdk-global-overlay-wrapper:has(pf-confirm-mat-modal a[href*='getproven.com/privacy'])","pf-confirm-mat-modal a[href*='getproven.com/privacy']","#cookie-container .navbar-cookies","#cookie-container #accetta-cookie .cookie-container-setting","#cookie-container","#accetta-cookie input[type=checkbox]:checked:not(:disabled)","#accetta-cookie .accept","acconsenti-cookie=1",".cookie-banner[data-available-cookies]",".cookie-banner[data-available-cookies] .reject-cookies","CookieConsent=[]","#gtm_privacy","pwinteraction=","[data-aid=FOOTER_COOKIE_BANNER_RENDERED]","[data-aid=FOOTER_COOKIE_BANNER_RENDERED] [data-aid=FOOTER_COOKIE_DECLINE_RENDERED]","[data-aid=FOOTER_COOKIE_BANNER_RENDERED][style*=transform]","a[href^=\"https://policies.google.com/technologies/cookies\"","form[action^=\"https://consent.google.\"][action$=\"/save\"],form[action^=\"https://consent.youtube.\"][action$=\"/save\"]","form[action^=\"https://consent.google.\"][action$=\"/save\"]:has(input[name=set_eom][value=true]) button,form[action^=\"https://consent.youtube.\"][action$=\"/save\"]:has(input[name=set_eom][value=true]) button",".glue-cookie-notification-bar",".glue-cookie-notification-bar__reject",".HTjtHe#xe7COe",".HTjtHe#xe7COe a[href^=\"https://policies.google.com/technologies/cookies\"]",".HTjtHe#xe7COe button#W0wltc","SOCS=CAE",".govuk-cookie-banner__message",".govuk-cookie-banner__message .govuk-button","#gravitoCMPRoot","#gravitoCMPRoot [id^=gravito][id$=-layer1-accept-all]","#gravitoCMPRoot [id^=gravito][id$=-layer1-reject-all]","#gravitoCMPRoot [id^=gravito][id$=-layer1-settings]","#gravitoCMPRoot [id^=gravito][id$=-layer2-reject-all]","gravitoData","[data-test=\"modal-cookie-bottom-bar\"], [data-test=\"section-cookieModal\"]","[data-test=\"modal-cookie-bottom-bar\"]","[data-test=\"button-customizeCookie\"]","[data-test=\"modal-cookie-customize\"]","[data-test=\"modal-cookie-customize\"] input[role=\"switch\"]:checked:not([disabled])","[data-test=\"modal-cookie-customize\"] [data-test=\"button-submit\"], dialog:has([data-test=\"modal-cookie-customize\"]) [data-test=\"button-submit\"]","[data-test=\"section-cookieModal\"] [data-test=\"button-customize\"]","[data-test=\"section-customizeModal\"]","[data-test=\"section-customizeModal\"] input[data-ischecked=\"true\"]:not([disabled])","[data-test=\"section-customizeModal\"] [data-test=\"button-save\"]","gpc_ad=0","cp_advertisement=0","#gr-consent-layer-area","#gr-consent-layer","#gr-btn-more-options","#gr-btn-legitimate-partners","#toggleLegitimateCheckbox","#toggleLegitimateCheckbox:not(:checked)","#gr-btn-save-exit-primary",".bhh-cookie-banner",".bhh-cookie-banner .bhh-cookie-banner__btn--close, .cookie-banner .cookie-banner__btn--close",".bhh-cookie-banner__btn--close, .cookie-banner__btn--close","#cookiebanner.cookiebanner__restrictive","#c-cookiebanner.c-cookiebanner",".js-banner__container .js-banner-button-confirm-selection",".js-banner__container input.js-banner-control__element:checked:not(:disabled)","gsbbanner=closed","#guesty-be-root .cookies__block","#guesty-be-root","#guesty-be-root .cookies__block .cookies__btn--decline","cookiePolicyAccepted=0","div[class^='overlay-cookie-uuid-']","div[class^='overlay-cookie-uuid-'] [class^='button-container-cookie-uuid-']","div[class^='overlay-cookie-uuid-'] [class^='accordion-container-cookie-uuid-']","div[class^='overlay-cookie-uuid-'] button[class*='btn-default-cookie-uuid-']","div[class^='overlay-cookie-uuid-'] input[class^='cookie-uuid-'][id$='-legitimate-interest']","div[class^='overlay-cookie-uuid-'] input[class^='cookie-uuid-'][type='checkbox']:checked",".cookies-bar__close-button","%22advertising%22:0","allow_marketing=deny","#preferences-box","#preferences-box [data-js=open-settings]","#preferences-box [data-js=select-preferences]","#preferences-box [data-js=preferences-form] input[value=mandatory]","consent_status={\"consent_all\":\"denied\",\"consent_personalized\":\"denied\"","shb-cookie-consent","shb-cookie-consent [data-testid=\"CookieConsent_modal\"]","shb-cookie-consent [data-testid=\"cookie_consent_accept_only_necessary_btn\"]","shb-cookies-consent=false","#modal-host > div.no-hash > div.window-wrapper","#modal-host > div.no-hash > div.window-wrapper, div[data-testid=qualtrics-container]","#modal-host > div.no-hash > div.window-wrapper > div:last-child a[href=\"/privacy-settings\"]","div#__next","#__next div:nth-child(1) > button:first-child",".cookie-info:has(a[href*=\"close-policy.cfm\"])",".cookie-info a[href*=\"close-policy.cfm\"]","hg-privacy","hg-privacy #Cookies_Decline",".hkd-cookie-banner",".hkd-cookie-banner .hkd-cookie-banner-button-group","next-route-announcer",".hkd-cookie-banner-button-group > button:nth-of-type(2)","cookie-consent=essential",".cookie-consent-popup",".cookie-consent-popup #banner-accept-btn",".cookie-consent-popup #banner-reject-btn",".cookie-consent-popup #banner-cookie-setting-btn",".settings-page #settings-only-required-btn","groups=C0001:1,C0002:0,C0003:0,C0004:0",".cbanner-govuk-cookie-banner",".cbanner-govuk-cookie-banner button[value=reject]",".cbanner-govuk-cookie-banner button:not([value])","%22measurement%22:false","dialog[data-cookie-consent]:has([data-cookie-accept])","dialog[data-cookie-consent] [data-cookie-accept]","a[data-cookie-accept=\"functional\"]","#cookie-selector","#cookie-selector [data-testid=\"CookiesCheckbox__DeclineNonEssential\"]","__mcons=false","__acons=false","[data-test=\"cookie-consent-notification\"]","[data-test=\"cookie-consent-notification\"] [data-test=\"accept-button\"]","[data-test=\"cookie-consent-notification\"] [data-test=\"dismiss-button\"]","[data-test=\"cookie-consent-notification\"] [data-test=\"settings-button\"]","[data-test=\"cookie-consent-modal\"] [data-test=\"accept-button\"]","#hu.hu-wrapper","#hu.hu-visible","#hu-cookies-save","#hs-eu-cookie-confirmation","#hs-eu-decline-button","#hs-eu-close-button","#JOISH987_bar_holder","#JOISH987_bar_holder #JOISH987_bar","#JOISH987_rejectBar_btn","#JOISH987_inlineRejectBar_btn","#cookie-modal","#cookie-modal #gdpr-customize-settings","#cookie-modal #gdpr-reject-all","#cookie-modal #gdpr-save-settings","IB_PRIV_PREFS=1%7C1%7C1","body > #idxrcookies","body > #idxrcookies #idxrcookiesKO","#gdpr-cookie-message","#gdpr-cookie-message #gdpr-cookie-advanced","#gdpr-cookie-types","#gdpr-cookie-types input[type=checkbox]:checked:not(:disabled)","#gdpr-cookie-message #gdpr-cookie-accept2","#gdpr-cookie-message #gdpr-cookie-accept","#handlebars-cookie-confirm","#gdpr-cookie-message #gdpr-cookie-accept-post","cookieControl=true","#toast-container.ck-tstr #ck_set","#cmp_settings .cmp__button--reject","cmp_ck=3","body.page-ipublic #div-cookies","body.page-ipublic #div-cookies button[onclick=\"acceptCookies()\"]","#ipc_cookie_confirmation","#ipc_cookie_confirmation .cookie_confirmed_and_close","ipc_cookie=confirmed",".base-footer > .cookie-policy",".base-footer > .cookie-policy .btn-cookie","[data-in2-modal-root-node]","[data-in2-modal-root-node] .in2-modal-deny-button","[data-in2-modal-root-node] .in2-modal-checkbox__input:checked:not(:disabled)","[data-in2-modal-root-node] [data-in2-modal-save-button]","in2cookiemodal-selection=[%22essential%22]","cookie-consent-element","\"isSelected\":false",".q-notifications .q-notification:has(a[href=\"/cookie-policy\"])",".q-notifications .q-notification a[href=\"/cookie-policy\"]","module-rgpd-component","cookieConsent=consent_1",".accept-cookie",".accept-cookie > .accept-cookie-inner","xpath///*[contains(@class, 'accept-cookie')]//*[contains(text(), 'Decline')]","cookie-pref=rejected","[data-preact=\"cookie-banner/index\"] .js-cookiebar","[data-preact=\"cookie-banner/index\"] .js-cookiebar .js-cookie-deny",".gebaeck-notice",".gebaeck-notice .gebaeck-notice__buttons",".gebaeck-notice button.btn--privacy-notice-only-necessary",".gebaeck-notice button.btn--gebaeck-notice-config, .gebaeck-notice button.btn--privacy-notice-config",".gebaeck-notice-popup",".gebaeck-notice-popup input[type=checkbox]:checked:not(:disabled)",".gebaeck-notice-popup button.btn--gebaeck-notice, .gebaeck-notice-popup button.btn--privacy-notice","privacy=","form.rodo-popup","form.rodo-popup button.rodo-popup-main-settings","form.rodo-popup button.rodo-popup-reject","#stopka-polityka","#stopka-polityka #stopka-polityka-zamknij","#stopka-polityka-zamknij","prywatnosc=tak","#elGuestTerms[data-role=\"guestTermsBar\"]","xpath///div[@id='elGuestTerms'][@data-role='guestTermsBar'][.//a[@data-action='dismissTerms']][not(.//form)][count(.//a[contains(@class,'ipsButton')] | .//button) <= 1][contains(translate(., 'COKIE', 'cokie'), 'cookie')]",".privacy-consent--backdrop",".privacy-consent--modal",".privacy-consent--modal [data-testid='confirm-selection']",".privacy-consent--modal #confirmSelection",".m-cookie-banner[data-id=\"cookie-banner\"]",".m-cookie-banner[data-id=\"cookie-banner\"] [data-id=\"cookie-manage\"]","#ccc-icon","#ccc-module .ccc-reject-button","\"optionalCookies\":{","\"revoked\"","#iubenda-cs-banner",".iubenda-cs-accept-btn","#iubenda-cs-banner .iubenda-ccpa-opt-out","#ameConsentUI","body.cp-banner-visible",".iubenda-cs-reject-btn",".iubenda-cs-customize-btn",".iub-btn-reject","#iubFooterBtn","#iubenda-alert .iubenda-button-confirm","#iubenda-cs-banner .iubenda-cs-close-btn","uspString%22%3A%221YY-",".js-jcookie",".js-jcookie .js-jcookie-allow",".js-jcookie.active",".widget_eu_cookie_law_widget","#jix-cookie-consent-modal","#jix-cookie-consent-modal input.jix-cookie-consent-selection:checked:not(:disabled)","#jix-cookie-consent-accept-selected","#cookiesAlertMsg.cookies-alert","#cookiesAlertMsg.cookies-alert #cookies_alert_btn","div[class^=pecr-cookie-banner-]","button[data-test^=manage-cookies]","label[data-test^=toggle][class*=checked]:not([class*=disabled])","button[data-test=save-preferences]","[data-testid=\"jkl-cookie-consent-godta\"]","[data-testid=\"jkl-cookie-consent-nekt\"]","[id^=\"jkl-cookie-modal\"] input[type=\"checkbox\"]:checked","\"statistics\":\"denied\"",".js-cookie-consent:has(.cookie-consent__settings-save)",".js-cookie-consent .cookie-consent__settings-save",".js-cookie-consent.cookie-consent--open .cookie-consent__button--secondary",".js-cookie-consent .cookie-consent__button--secondary",".js-cookie-consent .cookie-consent__option-checkbox:checked",".js-cookie-consent.cookie-consent--open",".consent-banner:has(.consent-close-icon-wrapper)",".consent-banner a.consent-close-icon-wrapper[data-pt-name=\"consent-closed\"]","cbc=true",".js-cp-box",".js-cp-box .js-cp-accept-all-button",".js-cp-box .js-cp-reject-all-button",".js-cp-box .js-cp-settings-button",".js-cp-box .js-cp-settings-box",".js-cp-box .new-cp-content-settings-options-one-cookie.on:not(.disabled)",".js-cp-box .js-cp-accept-selected-button","cookiepolicyinfo_new",".cookie-bar",".cookie-bar .cookie-bar__message,.cookie-bar .cookie-bar__buttons","cookies-state=accepted","#consent-manager #consent-banner #consent-banner-btn-close","#consent-manager #consent-banner","#consent-manager #consent-banner-btn-close",".ui-dialog[aria-describedby=\"cookies\"]","#cookies > #cookies-info #btnCookiesAll","#cookies-info #btnCookiesReject","#cookies-info #btnCookiesOptions","#cookies-options #btnCookiesSelected","#cookies-options input[type=\"checkbox\"]:checked",".gdprPopup:has(> .gdprPopupContainer > .gdprButton)","script#kasp-cookie-alert-js",".gdprPopup > .gdprPopupContainer > .gdprButton",".gdprPopup","#lanyard_root div[role='dialog']","#ketch-banner","#ketch-modal","#lanyard_root [class*='ketch-fixed']","#lanyard_root button[aria-label^='Reject' i], #ketch-banner button[aria-label^='Reject' i]","#lanyard_root [aria-describedby=preference-description], #lanyard_root [aria-describedby=modal-description], #ketch-modal, #ketch-purposes-modal, #ketch-preferences","#lanyard_root button[class*=confirmButton], #lanyard_root div[class*=actions_] > button:nth-child(1), #lanyard_root button[class*=actionButton], #ketch-modal button[aria-label='Confirm'], #ketch-purposes-modal button[aria-label='Confirm'], #ketch-modal button[aria-label='Save Settings'], #ketch-purposes-modal button[aria-label='Save Settings']","#ketch-banner-button-tertiary","#lanyard_root [aria-describedby=banner-description]","#lanyard_root div[class*=buttons] > button[class*=secondaryButton], #lanyard_root button[class*=buttons-secondary], #ketch-banner-button-secondary","#lanyard_root [id^='ketch-banner-buttons-container'] > button:only-child","#lanyard_root [aria-describedby=preference-description],#lanyard_root [aria-describedby=modal-description], #ketch-preferences, #ketch-purposes-modal","#lanyard_root button[class*=rejectButton], #lanyard_root button[class*=rejectAllButton], #ketch-modal button[aria-label='Reject All'], #ketch-purposes-modal button[aria-label='Reject All']","#lanyard_root input[type=checkbox][role=switch][aria-checked=true]:not(:disabled)","_ketch_consent_v1_","#kixell_st .kstoverlay","#kixell_st .kstp","#kixell_st .kstp .stno",".cc-container.cc-noselect",".cc-container .cc-box .cc-section-landing .cc-btn-reject",".cc-container.displayed .cc-section-landing",".cc-container .cc-section-landing .cc-btn-reject","cookie_consent={\"status\":\"rejected\"","#xp-cookie-banner-root dialog.xp-cookie-banner","#xp-cookie-banner-root dialog.xp-cookie-banner[open]",".xp-cookie-banner .xp-cookie-wrapper--buttons button[data-button=\"secondary_cta\"]","klp-marketing-consent=false","body.kolibri [data-testid=\"cookie-widget\"]","body.kolibri [data-testid=\"cookie-widget\"] button.k-button--primary + button.k-button--tertiary","%22advertising%22%3Afalse%2C%22hasConsented%22%3Atrue",".consentForm__container",".consentForm__root .consentForm__acceptButton[data-accept-action=selected]",".consentForm__root",".consentForm__optOutItem input:checked",".consentForm__acceptButton[data-accept-action=selected] button","optOutAccepted=true","modal-box[data-options*=\"cookies\"] .modal-object--cookie",".modal-object--cookie [data-js-cookies-decline]","#kit-ccm","#kmcc-cookie-bar","#kmcc-cookie-bar.kmcc-cookie-bar--visible","#kmcc-cookie-bar .js-kmcc-extended-modal-button[data-url$=\"cookie_preferences\"]","#kmcc-accept-some-cookies",".js-kmcc-btn-toggle:checked","analyzing_cookie%22%3A%22false%22%2C%22marketing_cookie%22%3A%22false",".cookie-settings-message",".cookie-settings-background",".cookie-settings-message #frmCookiesBanner",".cookie-settings-message .cookie-settings-message-close-link",".cookie-settings-message .cookie-settings-manage","#frmCookiesBanner","#frmCookiesBanner input[type=checkbox]:checked",".cookie-settings-message .cookie-settings-message-save-link","#_evh-ric","#_evh-ric #btn_donotaccept","__cpmtAccept=false","#lab-consent","#lab-consent .lab-consent-reject","lab_analytics_consent=denied",".privacy-notification[data-cookie-name]",".privacy-notification[data-cookie-name] #js-privacy-notification-ok","#js-privacy-notification-ok",".cookie-consent.cc-banner","#cc-settings-form input[name=\"cookie_consent_types[]\"]","input[type=hidden][name=\"cookie_consent_types[]\"] ~ div > button[type=submit]","input[type=hidden][name=\"cookie_consent_types[]\"] ~ div > button[type=button]","#cc-settings-form button[type=submit]","#cc-settings-form input[type=checkbox]:checked:not(:disabled)",".lcc-modal.js-lcc-modal-alert",".lcc-modal.js-lcc-modal-alert .js-lcc-settings-toggle",".lcc-modal.js-lcc-modal-settings",".lcc-modal.js-lcc-modal-settings input[type=checkbox]:checked:not(:disabled)",".lcc-modal.js-lcc-modal-settings .js-lcc-settings-save","__cookie_consent=false",".eu-popup:has(form[action$=\"/saveTheCookie\"])",".eu-popup form[action$=\"/saveTheCookie\"] input[type=checkbox]",".eu-popup:has(form[action$=\"/saveTheCookie\"]) #rejectAllButton",".eu-popup form[action$=\"/saveTheCookie\"] input[type=checkbox]:checked:not(:disabled)",".eu-popup:has(form[action$=\"/saveTheCookie\"]) #saveButton","#lw-widget-root #lw-banner","#lw-widget-root #lw-banner.lw-banner-visible","#lw-banner.lw-banner-visible .lw-consent-reject","#lw-banner.lw-banner-visible","\"marketing\":{\"wanted\":false}","#jmdCookieConsentWrapper","[data-cc-window] [data-cc-popup]","[data-cc-window] [data-cc-popup] [data-cc-action=allow]","[data-cc-window] [data-cc-popup] button[data-cc-action=dismiss]","[data-cc-window] [data-cc-popup] [data-cc-action=close-popup]","cookieconsent_status=dismiss",".lia-cookie-banner-alert",".lia-cookie-banner-alert .AjaxFeedback",".lia-cookie-banner-alert a.lia-cookie-banner-alert-reject","#p_p_id_com_liferay_cookies_banner_web_portlet_CookiesBannerPortlet_","script[src*=\"otSDKStub\"]","#_com_liferay_cookies_banner_web_portlet_CookiesBannerPortlet_declineAllButton","CONSENT_TYPE_PERFORMANCE=false","#lgcookieslaw_banner,#lgcookieslaw_modal,#lgcookieslaw-modal,.lgcookieslaw-overlay,.lgcookieslaw_overlay",".lgcookieslaw-reject-button-enabled,#lgcookieslaw-overlay,.lgcookieslaw-overlay",".lgcookieslaw-reject-button-enabled .lgcookieslaw-reject-button",".lgcookieslaw-reject-button-enabled",".artdeco-global-alert[type=COOKIE_CONSENT]",".artdeco-global-alert[type=COOKIE_CONSENT] button[action-type=DENY]","#cookie-notice.fixed:has(#accept-cookies)","#cookie-notice.fixed #accept-cookies","#lta-cookies-banner","#js-lta-cookie-modal-trigger","#lta-cookies-modal","#lta-cookies-form input[type=radio][id^=decline-]","#js-lta-cookie-modal-set","%22perf%22:false","#macaron_cookie_box","#macaron_cookie_box .macaronbtn",".macaronbtn.refuse",".macaronbtn.letmechoose",".macaronbtn.letmechoose.open","#cookie_description .paragraph","#cookie_description input[type=checkbox]:checked:not(:disabled)",".macaronbtn.confirmselection","_deCookiesConsent","dialog.mf-cookie-modal-container","dialog.mf-cookie-modal-container .mf-decline","mf_cookie_consent=0",".cookies-prompt__banner",".cookies-prompt__wrapper .cookies-prompt__banner",".cookies-prompt__banner_preview",".cookies-prompt__banner_preview .cookies-prompt__actions-btn.btn-secondary",".cookies-prompt__actions-wrap_details",".cookies-prompt__banner_details .switch input:checked:not([disabled])",".cookies-prompt__actions-wrap_details .cookies-prompt__actions-btn.btn-secondary","cookies_consent=",".mco-consent-pop-up",".mco-consent-slide-up",".mco-consent-slide-up__backdrop",".mco-overlay:has(.mco-consent)","#mco-consent","[class*=\"mco-consent-\"][class*=\"__button-decline\"]","\"acceptedAll\":false","div[aria-labelledby=pwa-consent-layer-title]","div[class^=StyledConsentLayerWrapper-]","div[aria-labelledby^=pwa-consent-layer-title]","button[data-test^=pwa-consent-layer-deny-all]","form[data-test=pwa-consent-layer] [role=switch][aria-checked=true]","button[data-test^=pwa-consent-layer-save-settings]","|comfort:0",".cookie-consent-simple-dialog",".cookie-consent-simple-dialog .oo-ui-processDialog-actions-other a",".cookie-consent-simple-dialog .oo-ui-processDialog-actions-other .oo-ui-buttonWidget:not(.oo-ui-flaggedElement-progressive) a",".cookie-consent-detailed-dialog .oo-ui-processDialog-actions-primary a",".cookie-consent-detailed-dialog input[type=checkbox]:checked:not(:disabled)","cookieconsent_dialog_dismissed=dismissed","#mensajeCookies","#divConfigCookies","#mensajeCookies .cajaCookies #btnAcceptAll","#mensajeCookies #btnAcceptNoAllCookies","#divConfigCookies #btnAcceptNoCookies","#mensajeCookies .cajaCookies","#mensajeCookies #btnConfigCookies",".cookie-consent-banner-opt-out",".cookie-consent-banner-opt-out__action--key-customize",".cookie-consent-banner-opt-out__action--key-save",".cookie-consent-banner-opt-out__modal","%22advertising%22%3Afalse","%22traceability%22%3Afalse","cmm-cookie-banner","#cookies-disclaimer-modal","#cookies-disclaimer-modal #cookies-disclaimer-modal-settings","#cookies-disclaimer-modal #cookies-disclaimer-modal-accept","#cookies-disclaimer-modal-settings","#cookies-settings-modal-header","#cookies-settings-modal-statistics-switch:checked","#cookies-settings-modal-confirm","\"googleAnalytics\":false","[data-testid=\"cookie-policy-dialog\"]","[data-testid=\"cookie-policy-manage-dialog\"]","[data-testid=\"cookie-policy-dialog\"] [data-cookiebanner=\"accept_only_essential_button\"], [data-testid=\"cookie-policy-manage-dialog\"] [data-cookiebanner=\"accept_only_essential_button\"]","[data-cookiebanner=\"accept_only_essential_button\"]",".cmp_gdpr .fondo-cmp",".cmp_gdpr #btn-gdpr-accept",".cmp_gdpr #btn-gdpr-configure",".cmp_gdpr .bt-final.footer button.bt-izq-m","cmp-cl=AA","#wcpConsentBannerCtrl","#msCookieBanner","#msCookieBanner.msCookieBanner",".bottom-cookie-wrap:has(.js-bottom-cookie-close)",".bottom-cookie-wrap .js-bottom-cookie-close","#gdprCookieBar","#gdprCookieBarOverlay",".mst-gdpr__cookie-bar-wrapper",".mst-gdpr__cookie-bar-overlay",".mst-gdpr__cookie-bar .mst-gdpr__buttons,.mst-gdpr-cookie-bar-wrapper .mst-gdpr-buttons",".mst-gdpr__buttons [data-trigger-settings=decline],.mst-gdpr__buttons button[\\@click=handleDecline],.mst-gdpr-cookie-bar-wrapper button[\\@click=handleDecline]",".mst-gdpr__buttons [data-trigger-settings=decline]",".mst-gdpr__buttons button[\\@click=handleDecline]",".mst-gdpr-cookie-bar-wrapper button[\\@click=handleDecline]",".mst-gdpr__buttons [data-trigger-settings=trigger]",".mst-gdpr__buttons button[\\@click=openSettings]","[data-mst-gdpr-settings-apply],.mst-gdpr__cookie-settings--success-btn,[x-on\\:click=save]","input.checkbox[data-group-id]:not([disabled]):checked","[data-mst-gdpr-settings-apply]",".mst-gdpr__cookie-settings--success-btn","[x-on\\:click=save]","gdpr_cookie_consent=","#cookies.modal:has(.aceptar-cookies)","#configuracion-cookies.modal","#cookies.modal button[data-bs-target=\"#configuracion-cookies\"]","#cookies.modal .aceptar-cookies","#configuracion-cookies .aceptar-cookies","#configuracion-cookies input[value=analytics-cookies]:checked","#configuracion-cookies input[value=analytics-cookies]","div[role=\"dialog\"]:has(button#necessary[role=\"switch\"]):has(button#marketing[role=\"switch\"]) [role=\"tablist\"]","div[role=\"dialog\"]:has(button#necessary[role=\"switch\"]):has(button#marketing[role=\"switch\"])","div[role=\"dialog\"]:has(button#necessary[role=\"switch\"]) div:not([role=\"tablist\"]) > button:nth-child(3):last-child","decided=true","#__consent .md-consent__inner","#__consent .md-consent__overlay","#__consent form[name='consent'] .md-consent__settings input[type='checkbox']","#__consent:not([hidden]) .md-consent__inner","#__consent .md-consent__settings input[type='checkbox']:checked","#__consent .md-consent__controls button.md-button--primary","#cookiesdirective","#cookiesdirective #explicitreject","dialog[data-testid=\"modal-dialog\"]:has([data-testid=\"uc-button-decline\"])","dialog[data-testid=\"modal-dialog\"] [data-testid=\"uc-button-decline\"]","dialog[data-testid=accept-our-cookies-dialog]","#banner-manage","#pc-confirm","#moove_gdpr_cookie_info_bar","#moove_gdpr_cookie_info_bar:not(.moove-gdpr-info-bar-hidden)",".moove-gdpr-infobar-reject-btn","#moove_gdpr_cookie_info_bar .change-settings-button","#moove_gdpr_cookie_modal",".moove-gdpr-modal-save-settings","#msg-cookie:has(#hide-msg-cookie)","#msg-cookie #hide-msg-cookie","#msg-cookie",".cookies-policy.optional:has(.cookies-options a.cancel)",".cookies-policy.optional .cookies-options a.cancel",".cookies-policy.optional.show .cookies-options a.cancel",".cookies-policy.optional .cookies-options","\"marketing\":false,\"analytic\":false,\"saved\":true","#cookie_consent_wrapper #cookie_consent.privacy_headsup","#cookie_consent_wrapper #submit_privacy_consent1","#cookie_consent #cookie_only_necessary2","#gCookieConfirmToast","#gCookieConfirmDimmed","#gCookieConfirmToast .g-cookie-btn-deny","applyCookie=%7B%22typeArr%22%3A%5B%22NECESSARY%22%5D","#nhsuk-cookie-banner","#nhsuk-cookie-banner__link_accept","[is=tracking-consent] form.tc-banner","[is=tracking-consent] button[name=tracking_command][value=deny_all]",".bpPrivacy",".bpPrivacy .bpPrivacy_button-close",".govpl.cookie-bar-container",".govpl.cookie-bar-container .cookiebar-close",".govpl.cookie-bar-container:not(.cookie-bar-hide) .cookiebar-close","cookie-message-bar=true","div.fixed.rounded-2xl.bg-background-secondary:has(> div.flex > button[class*=\"btn--skin-secondary___\"] + button[class*=\"btn--skin-primary___\"])","div.fixed.rounded-2xl.bg-background-secondary > div.flex > button[class*=\"btn--skin-secondary___\"]:first-child","r_consents=%7B%22required%22%3Atrue%2C%22analytics%22%3Afalse",".js-ne-piwik-cookies",".js-ne-piwik-cookies-overlay",".js-ne-piwik-cookies .ne-piwik-cookies__btn-manage",".js-ne-piwik-cookies .ne-piwik-cookies",".ne-piwik-cookies__btn-manage",".ne-piwik-modal__btn-check-choosen",".ne-piwik-modal input.ne-piwik-modal__checkbox-input:checked:not(:disabled)","ppms_privacy_","%22analytics%22:{%22status%22:0","ccm-notification",".cookie-manager .modal-mask",".cookie-manager .modal-mask .accept-cookie-settings",".cookie-manager .modal-mask .decline-cookie-settings",".cookie-manager .modal-mask input[type=\"checkbox\"]:checked:not(:disabled)",".cookie-manager .modal-mask .save-cookie-settings","#privacy-banner.nyuuninav--privacy-banner",".nyuuninav--privacy-banner .nyuuninav--privacy-banner__accept-button",".nyuuninav--privacy-banner:not(.nyuuninav--privacy-banner--hide)",".nyuuninav--privacy-banner__accept-button","privacy_banner=",".js-occ-gdrp-modal",".js-occ-gdrp-modal .js-occ-gdrp-modal__btn-modal-gdpr-settings",".js-occ-gdrp-modal.is-visible .js-occ-gdrp-modal__btn-modal-gdpr-settings",".js-occ-gdrp-modal .js-occ-gdrp-modal__btn-modal-gdpr-settings:not(.settings-active)",".js-occ-gdrp-modal .js-occ-gdrp-modal__btn-modal-gdpr-settings.settings-active",".js-occ-gdrp-modal .js-cookie-category:checked","occ_gdpr_settings","[data-testid=\"cookies-overlay__container\"]","[data-testid=\"cookies-overlay__container\"] [data-testid=\"dismiss-cookies-banner\"]","cookieBarSeenV2=true",".tx-om-cookie-consent",".om-cookie-panel[data-omcookie-panel]",".active[data-omcookie-panel]","[data-omcookie-panel-save=min]","input[data-omcookie-panel-grp]:checked:not(:disabled)","[data-omcookie-panel-save=save]","#oc_cb_wrapper","#oc_cb_wrapper #oc_cb_btn","#o5-legal-banner-container","#o5-legal-banner-container .o5-legal-banner-container__close",".orejime-NoticePortal",".orejime-BannerWrapper",".orejime-banner-portal",".orejime-Notice, .orejime-Banner, .orejime-banner-portal .fr-consent-banner, .orejime-ModalWrapper",".orejime-Notice-declineButton, .orejime-Banner-declineButton, .orejime-banner-portal .fr-consent-banner",".orejime-Notice-declineButton, .orejime-Banner-declineButton, .orejime-banner-portal .fr-consent-banner__buttons li:nth-child(2) button",".orejime-ModalWrapper .orejime-AppToggles-disableAll, .orejime-ModalWrapper .orejime-PurposeToggles-disableAll",".orejime-ModalWrapper .orejime-Modal-saveButton","#CookieBanner.cookie-banner.drawer","#CookieBanner.cookie-banner.drawer.opened",".osano-cm-window,.osano-cm-dialog",".osano-cm-window",".osano-cm-dialog:not(.osano-cm-dialog--hidden)",".osano-cm-denyAll,.osano-cm-deny",".osano-cm-dialog--type_bar .osano-cm-dialog__close",".oax_cookie_consent_modal",".oax_cookie_consent_modal .oax-cookie-consent-select-necessary",".cookie-banner:has([data-ol-cookie-banner-set-consent])","[data-ol-cookie-banner-set-consent]","[data-ol-cookie-banner-set-consent=essential]","oa",".cc-window-wrapper:has(> .pd-cookie-banner-window)","pandectes-cmp",".cc-window-wrapper > .pd-cookie-banner-window",".pd-cookie-banner-window .cc-deny",".pd-cookie-banner-window .cc-settings",".pd-cp-ui-save",".pd-cp-ui-rejectAll","#passle-cookie-control-container #cookie-control","#passle-cookie-control-container","#passle-cookie-control-container.cookie-control_state--open #cookie-control","#cookie-control .cookie-control--decline","passleCookieControl={%22Accepted%22:false","#ccpaCookieContent_wrapper","#ccpaCookieBanner","#bannerDeclineButton","type%3Dexplicit","#gdprCookieBanner","#gdprCookieContent_wrapper","#overlay > .gdprBackgound","#overlay > .gdprBackgound > .gdprTitle","#overlay > .gdprBackgound > span[onclick]","pxCookie=Y","pe-cookies","TC_PRIVACY=1%40","#consent_block[widget=\"CookieTracker\"]","#consent_block [widget-attachpoint=\"basicAgree\"]",".cookie-wrapper .cookie-tip",".cookie-wrapper .cookie-tip__container",".cookie-wrapper .cookie-tip__text",".cookie-wrapper .cookie-tip__button > .button",".el-dialog.cookie-dialog",".el-dialog.cookie-dialog .el-switch.is-checked",".el-dialog.cookie-dialog .el-dialog__footer button.el-button--primary","allow_analysis=%22false%22","allow_analysis=false","#PiwikPROConsentForm-container",".PiwikPROConsentForm-overlay","#ppms_cm_popup_overlay","#PiwikPROConsentForm-container, #ppms_cm_popup_overlay #ppms_cm_reject-all, #ppms_cm_popup_overlay #ppms_cm_disagree","#PiwikPROConsentForm-container, #ppms_cm_popup_wrapper","#ppms_cm_reject-all, #ppms_cm_disagree","#ppms_consent_form_success_note_button","#PiwikPROConsentForm-reject-all","#PiwikPROConsentForm-toggle-details","#PiwikPROConsentForm-consents","button.PiwikPROConsentForm-consent-checkbox[aria-checked=true]:not([aria-required=true]), input.PiwikPROConsentForm-consent-checkbox:checked:not(:disabled)","#PiwikPROConsentForm-save","%22status%22:0","#cookies:has(> button.close > span.visuallyhidden)","#cookies > button.close > span.visuallyhidden","#cookies","#cookieBanner","#cookieBanner #openCookieBannerSettings","#cookieBannerSettings #CookieBannerSettingsRejectAll","#cookieBannerSettings","hpa=true","[data-cookie-bar]","[data-cookie-bar] [data-cb=\"acceptAll\"]","[data-cookie-bar] [data-cb=\"declineAll\"],[data-cookie-bar] [data-cb=\"saveNecessary\"]","[data-cookie-bar] [data-cb=\"declineAll\"]","[data-cookie-bar] [data-cb=\"saveNecessary\"]","plenty-shop-cookie=","#pr-cookie-notice #btn-cookie-allow",".pr-cookie-modal:not(._show) #pr-cookie-notice","#pr-cookie-notice #btn-cookie-decline","#pr-cookie-notice .pr-cookie-setting-btn","#pr-cookie-setting-bar .pr-actions-buttons button.decline","pr-cookie-consent=%5B%5D","#pmc-pp-tou--notice","aside[aria-labelledby=\"pmc-privacy-banner-heading\"]","aside[aria-labelledby=\"pmc-privacy-banner-heading\"] button","#js-consent-banner","#js-consent-banner #js-cookie-reject-button","#js-consent-banner #js-cookie-dismiss-button","cookie-consent=","#cookie-consent.c-cookie-banner","#cookie-consent.c-cookie-banner .c-cookie-banner__quickform","#cookie-consent .c-cookie-banner__quickform input[name='Purpose.Statistics'][value='False'] ~ input[type='submit']","%22statistics%22%3Afalse","#spopupCont","#spopupCont #poper #cookie-btn.spopupbtnok","#spopupCont #poper",".cookiesBanner",".cookiesBanner .wrapper-cookies","#acb-banner","#acb-banner #acb-accept-all-button","#acb-banner #acb-deny-all-button","#acb-banner input.acbCheckbox:checked:not([disabled])","#acb-banner #acb-close-button","PrestaShop-49722c247d445ea6ad5f50ec8153945a=0",".gdpr-wrapper",".gdpr-wrapper .gdpr-cookie-wrapper","#cookie-bar .cb-enable,#cookie-bar .cb-disable,#cookie-bar .cb-policy","#cookie-bar .cb-disable","cb-enabled=accepted",".azpp-cookie-consent","\"status\":\"reject_all\"","\"status\":\"do_not_sell\"",".privacyArea",".privacyArea .privacyTrigger.acceptAll","#modulePrivacy .privacyTrigger.acceptCustom",".privacyArea .privacyTrigger.rejectOptional","#modulePrivacy input[type=checkbox]:checked","privacy={\"necessary\":\"ok\"}",".c-cookie-banner-main.c-consent-window",".c-cookie-banner .c-cookie-banner-main.c-consent-window",".c-cookie-banner-main.c-consent-window[style*=\"visibility: visible\"]",".c-cookie-banner-main .c-cookie-banner-header-refuse-btn","elmo_vc={\"purposes\":[\"necessary\"]","#pro_euclp_cookies_box","#pro_euclp_cookies_box .pro_euclp_accept","[class*=\"notifycation_notifycation__\"]","[class*=\"notifycation_notifycation__\"] button[class*=\"notifycation_notifycationBtn__\"]","#euCookiesZone .european-union-cookies-agreement","body[data-page-initialized=true]","#euCookiesZone [data-testid=cookieBannerDismiss]","EUCookieOff=t","#pubtech-cmp","#pubtech-cmp #pt-actions","#pubtech-cmp #pt-close","#pubtech-cmp a[href*=\"pubtech_action_reject_all\"]","#cookieConsentContainer","#cookieConsentContainer [onclick^=\"purecookieDismiss\"], script[src*=\"purecookie\"]","xpath///div[@id='qtip-growl-container']/div[contains(@class,'qtip-jgrowl')][.//div[contains(@class,'qtip-title')][contains(., 'ookie')]]","xpath///div[@id='qtip-growl-container']/div[contains(@class,'qtip-jgrowl')][.//div[contains(@class,'qtip-title')][contains(., 'ookie')]]//a[contains(@class,'qtip-close')]","#qc-cmp2-main,#qc-cmp2-container","#qc-cmp2-container","#qc-cmp2-ui,#qc-cmp2-usp","#qc-cmp2-usp","#qc-cmp2-usp .qc-cmp2-list-item-header,#qc-cmp2-usp .qc-cmp2-toggle-switch","#qc-cmp2-usp .qc-cmp2-list-item:not(:has(.qc-cmp2-toggle-switch)) > .qc-cmp2-list-item-header","#qc-cmp2-usp .qc-cmp2-toggle-switch","#qc-cmp2-usp .qc-cmp2-toggle-switch > button[aria-checked=\"false\"]","#qc-cmp2-usp .qc-usp-ui-form-content button[mode=\"primary\"]","#qc-cmp2-mspa-success-modal button","#disagree-btn","#disagree-btn:not([disabled])",".qc-cmp2-summary-buttons button[mode=\"secondary\"]",".qc-cmp2-summary-buttons button[mode=\"secondary\"]:nth-of-type(2)",".qc-cmp2-summary-buttons button[mode=\"secondary\"]:nth-of-type(1)","#qc-cmp2-ui .qc-cmp2-consent-info",".qc-cmp2-toggle-switch > button[aria-checked=\"true\"]","#qc-cmp2-ui",".qc-cmp2-buttons-desktop > button[mode=primary]",".cookieconsent-popup:has(.ui-icon-wrench)",".cookieconsent-popup .cookieconsent-button-wrap button:has(.ui-icon-wrench)",".cookieconsent-edit-settings .cookieconsent-level-changer",".cookieconsent-level-changer > a:nth-of-type(2).activated",".cookieconsent-level-changer > a:first-of-type",".cookieconsent-edit-settings .cookieconsent-dialog-close-btn",".cookieconsent-edit-settings .cookieconsent-dialog-close","cookie_consent_level=","cookie_consent_level=tracking","cookie_consent_level=targeting","cookie_consent_level=functional","#consent_iframe","_svs=%7B%22v%22%3A1%2C%22c%22%3A%7B%221%22%3Atrue%2C%222%22%3Afalse%2C%223%22%3Afalse","#r42CookieBar","#r42CookieBar .cw-deny","#r42CookieBar[open] .cw-deny","#st_popup #st_popup_declineButton","#st_popup","feature-modular-cookiebanner-variant-one .cookiebanner-container","#modular-cookiebanner-variant-one-consent-level-button-1","feature-modular-cookiebanner-variant-one .cookiebanner-default-consent-button","RABO_PSL=1","[data-component=RADCookieOverlay] .CookieOverlay","[data-component=RADCookieOverlay] .CookieOverlay_Buttons","[data-component=RADCookieOverlay] .CookieOverlay_ButtonGroup > button:nth-child(2)","cookie=False","#js-legal-disclaimer.g-alert-cookie, #js-legal-disclaimer.cookie-consent-banner, #info-shell-legal-disclaimer, #oh-shell-legal-disclaimer","#raksha-consent-banner","#raksha-consent-overlay","#raksha-decline","#raksha-manage","#raksha-btn-reject","#cookie-policy-notification.r-sdk__policy-notification","#cookie-policy-notification .r-sdk__button","terms-notification=true","#_cpmt-iframe","#concentBanner","#concentPopup","#concentBanner .rdc-save-preferences, #concentPopup .rdc-save-preferences","#concentBanner, #concentPopup","#rcc-decline-button","*:has(> * > #rcc-confirm-button):not(:has(#rcc-decline-button))","#rcc-confirm-button","*:has(> * > #rcc-confirm-button) button:not(#rcc-confirm-button)","*:has(> * > #rcc-confirm-button)","*:has(> * > * > #rcc-confirm-button)[style*=\"position: fixed\"][style*=\"height: 100%\"]","div[consent-skip-blocker=\"1\"][id][data-bg]","div[consent-skip-blocker=\"1\"][id][data-bg] > dialog > div > div > div > div > div > a[role=button][id]","#cookie:has(a.remove_cookie[onclick*=\"/cookie/close\"])","xpath///div[@id='cookie']//a[contains(@class,'remove_cookie') and contains(@onclick,'/cookie/close') and (normalize-space(.)='OK' or normalize-space(.)='x' or normalize-space(.)='×')]","#cookie a.remove_cookie[onclick*=\"/cookie/close\"]","#cookie","#notification-bar:has(> #close-notification[aria-label=\"Sluit de cookiebanner\"])","#notification-bar > #close-notification[aria-label=\"Sluit de cookiebanner\"]","#notification-bar","#notification-bar > #close-notification","cookie_notification_shown=true",".consent-banner .consent--manage",".consent-banner .consent-banner-copy",".consent-modal .consent-bucket",".consent-modal input[type=checkbox]:checked",".consent-modal .consent-save",".rws-app > .cookie-modal","xpath///div[contains(@class, 'rws-app')]/div[contains(@class, 'cookie-modal')]//div[contains(@class, 'buttons')]//button[contains(normalize-space(.), 'nödvändiga')]","cookiesApproved=%5B%22REQUIRED%22%5D","#xcm-bar.xcm-bar","#xcm-bar.xcm-bar #xcm-btn","#xcm-bar.xcm-bar:not(.xcm-bar-hide)","#xcm-bar #xcm-btn","#xcm-bar.xcm-bar-hide","#mode-cookie-tip","#mode-cookie-tip .cookie-tip-close","cookie_tip_close=1","#consent-wrapper","#consent-wrapper > .button-container > button.close","cookie_consent_status=","#fg-consent-banner","#ff-consent-banner","[id$=\"-consent-banner\"] .consent-checkbox[data-key=\"ad_storage\"]","[id$=\"-consent-banner\"] #consent-reject-all","[id$=\"-consent-banner\"]","dialog[aria-labelledby='cookie-dialog-title']:has(#deny-consent-button)","dialog[aria-labelledby='cookie-dialog-title'] #deny-consent-button","dialog[aria-labelledby='cookie-dialog-title'][open]",".sv-cookie-management__banner",".sv-cookie-management__banner.sv--visible",".sv-cookie-management__banner .sv-manage-cookies",".sv-cookie-management__modal--visible","#functional-cookies:checked","label[for='functional-cookies']","#tracking-cookies:checked","label[for='tracking-cookies']",".sv-cookie-management__modal--visible .sv-save-close","#scCookieBanner:has(.sc-cookie-reject)","#scCookieBanner .sc-cookie-reject","#scCookieBanner","_consent=denied","[data-module=\"ds-cookie-notification\"]","[data-module=\"ds-cookie-notification\"] .js-accept-essential-cookies","cookiePermissions=eyJuZWNlc3NhcnkiOnRydWUsInByZWZlcmVuY2VzIjpmYWxzZSwic3RhdGlzdGljcyI6ZmFsc2UsImNhbXBhaWducyI6ZmFsc2UsIm1hcmtldGluZyI6ZmFsc2V9",".f-cmp-flyout-wrapper .f-gpc-banner",".f-cmp-flyout-wrapper .f-gpc-banner .f-banner-close-btn",".cc-window",".f-gpc-banner .f-banner-close-btn",".f-gpc-banner","#gdpr-cookie","#gdpr-cookie .js-allow-required","gdpr-cookie=eyJwcmVmZXJlbmNlIjpmYWxzZSwic3RhdGlzdGljIjpmYWxzZSwibWFya2V0aW5nIjpmYWxzZX0",".cookies-pdpa.fixed-bottom",".cookies-pdpa.fixed-bottom .btn-submit-pdpa",".stpd_cmp_wrapper",".stpd_cmp_wrapper .stpd_cmp_form",".stpd_cmp_wrapper .stpd_flexed_btns button[type=\"submit\"]",".stpd_cmp_wrapper .stpd_flexed_btns button[type=\"button\"]:not(.withdraw_consent)",".stpd_cmp_wrapper .stpd_purposes_list",".stpd_cmp_wrapper input[type=\"checkbox\"]:checked","euconsent-v2=","#SgCookieOptin","#SgCookieOptin .sg-cookie-optin-banner-button-accept-essential, #SgCookieOptin .sg-cookie-optin-box-button-accept-essential","cookie_optin=","#sg-cookiesBar #cookies-bar","#sg-cookiesBar","#sg-cookiesBar .btn-disable-all, #sg-cookiesBar .cookies-decline-all, #sg-cookiesBar #cookies-manage-save-modal","#sg-cookiesBar #cookies-bar .btn-disable-all","#sg-cookiesBar .cookies-decline-all","#sg-cookiesBar input[type=checkbox][id$=-modal]:checked:not(:disabled)","#sg-cookiesBar #cookies-manage-save-modal","sg-cookies-","-consent=1",".consents-modal",".consents-modal__footer consents-accept-necessary","#InfoCookieTlo","#CookieOknoUstawien","#InfoCookie.DolnaInformacjaCookie, #InfoCookieIntegracje.DolnaInformacjaCookie","#InfoCookieIntegracje","xpath///div[@id='InfoCookie']//span[@id='InfoAkcept'][contains(., 'Nie pokazuj')]","#InfoTylkoNiezbedneIntegracje","#InfoUstawieniaIntegracje","#CookieOknoUstawien input[type=checkbox]:checked:not(:disabled)","#CookieOknoUstawien .GotoweCookieOkno span","akceptCookie=tak","#shopify-pc__banner","#shopify-pc__banner__btn-decline","#dux-privacy","#dux-privacy [data-component-name=\"reject\"]","#dux-privacy:not([style*=\"opacity: 0\"]) [data-component-name=\"reject\"]","#dux-privacy[style*=\"opacity: 0\"]",".cookie-permission-container[data-cookie-permission]",".cookie-permission-container[data-cookie-permission] .js-cookie-configuration-button",".cookie-permission-container .js-cookie-permission-button",".cookie-permission-container .js-cookie-permission-button button",".cookie-permission-container .js-cookie-configuration-button button",".js-offcanvas-cookie-submit","cookie-preference=1","footer.pageFooter #cookieBanner.cookieBanner","footer.pageFooter #cookieBanner.cookieBanner.visible",".js-top-modal-window-container",".js-top-modal-window-container .modal-link[href*='shueisha.co.jp/privacy']",".js-top-modal-window-container .js-top-modal-content",".js-top-modal-window-container button.close-modal.js-top-modal-close-button",":is(#cookieBanner, .fixed_cookie_banner):has(a[href*='shueisha.co.jp/privacy'])",":is(#cookieBanner, .fixed_cookie_banner):has(a[href*='shueisha.co.jp/privacy']) :is(#cookieBannerCloseButton, .cookieBannerCloseButton)","#silktide-banner","#silktide-backdrop","#silktide-banner .reject-all","#silktide-banner .preferences","#silktide-modal .preferences-reject-all",".contentRender_name_plugins_common_cookie_banner",".contentRender_name_plugins_common_gdpr_banner",".contentRender_name_plugins_common_cookie_banner [data-sv-close-banner], .contentRender_name_plugins_common_gdpr_banner [data-sv-close-banner]",".contentRender_name_plugins_common_cookie_banner > :has([data-sv-close-banner]), .contentRender_name_plugins_common_gdpr_banner > :has([data-sv-close-banner])",".contentRender_name_plugins_common_cookie_banner, .contentRender_name_plugins_common_gdpr_banner","#sd-cmp","#sd-cmp [role='dialog']","#sd-cmp [role='button'][title='Close']","[data-t=\"site-notifications\"] [data-notice-key=\"cookie_usage\"]",".privacy-warning.permisive",".privacy-warning.permisive .close",".privacy-warning.permisive .close a, .privacy-warning.permisive .close button",".SP-CookieUsageNotification","xpath///button[contains(@class,'SP-CookieUsageNotification__ok')][normalize-space(.)='OK' or normalize-space(.)='Ok' or normalize-space(.)='Okay']",".SP-CookieUsageNotification[data-sp-cookie-usage-notification-bootstrapped]",".SP-CookieUsageNotification__ok",".sv-cookie-consent-banner",".sv-cookie-consent-banner form:has(input[name=\"necessary\"]):not(:has(input[name=\"analytics\"])) button[type=\"submit\"]",".sv-cookie-consent-banner button[type=\"button\"]",".sv-cookie-consent-banner button[type=\"submit\"][form]",".sv-cookie-consent-banner form input[type=\"checkbox\"]:checked:not(:disabled)",".sv-cookie-consent-modal",".sv-cookie-consent-modal form:has(input[name=necessary]):not(:has(input[name=analytics])) button[type=submit]",".sv-cookie-consent-modal .env-dialog__controls > button[type=button]",".sv-cookie-consent-modal button[type=submit][form]",".sv-cookie-consent-modal form input[type=checkbox]:checked:not(:disabled)",".sv-iw-cookie #cookie-banner",".sv-iw-cookie #cookie-banner button:nth-of-type(3)",".sv-iw-cookie #cookie-banner button:nth-of-type(2)",".sv-iw-cookie #cookie-banner button:first-of-type",".sv-iw-cookie #cookie-modal",".sv-iw-cookie #cookie-modal input[type=checkbox]:checked:not(:disabled)",".sv-iw-cookie #cookie-modal > div > button:first-of-type","#cookieBannerModal #cookie_consent_manage_accept_modal","#cookieBannerModal.is-open .cc-dialog","#cookieBannerModal [data-cc-open=cookieConsentModal]","#cookieConsentModal.is-shown .cc-dialog","#cookieConsentModal input[type=checkbox]:checked:not(:disabled)","#cookieConsentModal #cookie_consent_manager_confirm_top, #cookieConsentModal #cookie_consent_manager_confirm","consent_set=true","consent_marketing=false","consent_analytics=false",".block-cookie:has(.cookiebtns #cookie-required)",".block-cookie .cookiebtns #cookie-required","cookie-disclaimer=0","cookie-disclaimer=0%2C",".cookiePopup:has(#cookies .cookieWrapper)",".cookiePopup #cookies .cookie-actions .cookie-btn.deny",".cookiePopup #cookies .cookieWrapper",".cookiePopup #cookies .cookie-btn.deny span",".cookiePopup","%22marketingOnOff%22%3Afalse","#cookie-manager-window","#cookie-manager-window #cookie-manager-consent","#cookie-manager-consent input.form-check-input[type=checkbox]:checked:not([disabled])","#cookie-manager-window #accept-selected","%22AllowAnalytics%22%3Afalse",".w-cookie",".w-cookie-modal .w-cookie-actions button[name=accept]",".w-cookie-modal .w-cookie-form",".w-cookie-modal .w-cookie-option input[type=checkbox]:checked:not([disabled])","cookie_consent=REQUIRED",".snigel-cmp-framework","#sn-b-custom","#sn-b-save","snconsent","#cookie_modal","#cookie_modal #id_cookies_necessary","#cookie_modal #id_cookies_all","#cookiebar-tra","#cookiebar-tra #cb-RejectAll, #cookiebar #cb-RejectAll","#cb-RejectAll","cookieConsent=",".sol-cookie-message",".sol-cookie-message .sol-cookie-ok",".cookies-banner .cookies-banner__button-group .cookies-banner__reject",".cookies-banner .cookies-banner__reject","_SC_analytics=reject","#cookies_message","#cookies-message-modal","#cookies-close-deny, #cookies_frame > #cookies_close","#cookies-close-deny","#cookies_frame > #cookies_close","cookies_message_bar_hidden=true","cookies_google_targeting=false","cookies_message_hidden=true","body > div[id^='sp_message_container_']",".cookiebar:has(.cookiebar-ko)",".cookiebar .cookiebar-buttons .cookiebar-ko","#opt-in .optin","#opt-in .optin #optin--acceptAll","#opt-in #optin--rejectAll, #opt-in #optin--onlyNeeded",".popup-box.popup-cookie:has(.popup-default-box [data-accept])",".popup-box.popup-cookie .popup-default-box [data-accept]",".popup-box.popup-cookie",".popup-box.popup-cookie .popup-close",".cookie-banner-mount-point",".cookie-banner-mount-point section.gdpr-cookie-banner :is(button.decline, button.manage)",".cookie-banner-mount-point section.gdpr-cookie-banner",".cookie-banner-mount-point button.decline",".cookie-banner-mount-point button.manage",".cookie-banner-manager .manage-cookies-overlay",".cookie-banner-manager .manage-cookies-overlay label.sqs-toggle--on input",".cookie-banner-manager .manage-cookies-overlay button.save",".cookie-banner-mount-point section[aria-label='Cookie banner'] button.accept",".cookie-banner-mount-point section[aria-label='Cookie banner'] :is(button.decline, button.manage)",".cookie-banner-mount-point section[aria-label='Cookie banner']","#cookie-consent-banner #accept-cdp-cookie","#reject-cdp-cookie","squiz.cdp.consent","[x-data='consentBanner'] button[\\@click*='consentBanner.acceptAll']","[x-data='consentBanner']","[x-data='consentBanner'] button[\\@click*='consentBanner.rejectAll']","[x-data='consentBanner'] button[\\@click*='expanded = true']","[x-data='consentBanner'] input[type='checkbox'][x-model]:checked:not(:disabled)","[x-data='consentBanner'] button[\\@click*='consentBanner.saveConsent']",".cookiepreferences_popup","#rejectAllButton","#_psaihm_main_div","#_psaihm_overlay","#_psaihm_main_div #_psaihm_id_accept_all_btn","#_psaihm_refuse_all","#_psaihm_button_param_accept","#_psaihm_table_container input._psaihm_consentbox:checked","#_psaihm_continue_without_accepting","_psac_gdpr_consent_given=1","_psac_gdpr_consent_purposes=;","#GDPRConsentManagerContainer","#GDPRConsentManagerContainer [data-atx-component='cookieConsent']","#GDPRConsentManagerContainer #explicit_consent","#GDPRConsentManagerContainer #ccmgt_explicit_preferences","#GDPRConsentManagerContainer #ccmgt_preferences_reject","CONSENTMGR=c1:0%7Cc2:0%7Cc3:0",".js-cookie-banner.cookie-banner",".js-cookie-banner.cookie-banner #cookie-banner__settings .js-cookie-settings__form",".js-cookie-banner.cookie-banner .cookie-banner__actions .js-cookie-banner-settings-btn","#cookie-banner__settings .js-cookie-settings__form","#cookie-banner__settings .js-cookie-settings__checkbox:checked:not(:disabled)","#cookie-banner__settings .cookie-settings__submit-btn","-consent-necessary=1","#controlled_banner-cookie_consent-consent_banner","#controlled_banner-cookie_consent-privacy_setting_banner","#controlled_banner-cookie_consent-consent_banner [data-search-key-button=reject_all_text]","#controlled_submit-cookie_consent-consent_banner-privacy_setting_banner_link","#controlled_banner-cookie_consent-privacy_setting_banner [data-search-key-button=reject_all_text]","#controlled_banner-cookie_consent-privacy_setting_banner [role=checkbox][aria-checked=true]","#controlled_banner-cookie_consent-privacy_setting_banner [data-search-key-button=save_settings_text]","#cookie_banner.cookie-banner:has(> a#cookie_banner_accept[href*=\"/accept_cookie/\"]), #page > div.busi:has(> a[href*=\"/accept_cookie/\"])","#cookie_banner.cookie-banner > a#cookie_banner_accept[href*=\"/accept_cookie/\"], #page > div.busi > a[href*=\"/accept_cookie/\"]","#cookie_banner.cookie-banner, #page > div.busi:has(> a[href*=\"/accept_cookie/\"])","[data-testid=\"CookiesReminder\"]","[data-testid=\"CookiesReminder\"] [data-testid=\"CookiesManage\"]","body:not(.disable-transition)","dialog[open] .cookies-select-modal","dialog[open] .cookies-select-modal .cookies-select-modal__buttons .ds-btn-apply-2-ds"," c=%7B%22essential",".cc-window.cc-type-opt-change[aria-describedby=\"cookieconsent:desc\"]",".cc-window.cc-type-opt-change[aria-describedby=\"cookieconsent:desc\"]:not(.cc-invisible)",".cc-window.cc-type-opt-change .cc-deny",".cc-window.cc-type-opt-change","div[class*=cookieBanner].pencraft","hideCookieBanner=","#CookieConsentBannerPlaceholder","#CookieConsentBannerPlaceholder .cookies-banner-container","#consCookie.popup-overlay","#consCookie.popup-overlay .cajaSetting","#consCookie.popup-overlay .contenedorCookies","#consCookie a.setting:not(.preferencias)","#consCookie a.setting.preferencias","#consCookie .cajaSetting input[type=checkbox]:checked:not(:disabled)","CONS=100","CONS=000","ui-cookie-consent .ui-cookie-consent__decline-button","#cookie-bar.cookie-bar","#cookie-bar #cookie-settings__save-settings, #cookie-bar #cookie-bar__settings-open","#cookie-bar:not(.cookie-bar--hidden)","#cookie-bar__settings-open","#cookie-settings #cookie-settings__save-settings","input[name='swis-avg-allow-stats']:checked","input[name='swis-avg-allow-tracking']:checked","#cookie-settings__save-settings","SWIS_AVG_ALLOW_STATS=false","SWIS_AVG_ALLOW_TRACKING=false",".js-consent-modal",".js-consent-modal #validate_cookie_btn, .js-consent-modal #validate_cookie_foreign_btn",".js-consent-modal .modal-content",".js-consent-modal #validate_cookie_foreign_btn",".js-consent-modal #unfold_cookie_btn",".js-consent-modal .cookie-selection",".js-consent-modal .cookie-selection input[type=checkbox]:checked:not(:disabled)",".js-consent-modal #validate_cookie_btn","_gtm_consent_prod=",".syno_cookie_element",".syno_cookie_element .btn_option",".syno_cookie_element .scb_dialog_body",".syno_cookie_element.scb_dialog input[type=checkbox]:checked:not(:disabled):not([readonly])",".syno_cookie_element.scb_dialog .scb_btn_save","syno_confirm_v5_answer","\"targeting\":false","div:has(> div:has(> a[aria-label=\"learn more about cookies\"]) + div.t-cookie-bar)","div:has(> a[aria-label=\"learn more about cookies\"]) + div.t-cookie-bar",".fc-consent-root .fc-dialog-container","div.t-cookie-bar","#consent-banner-main","#consent-banner-modal","#consent-banner-modal a[href=\"#reject\"]","#consent-banner-modal a[href=\"#settings\"]","#consent-banner-settings","#consent-banner-settings a[href=\"#reject\"]","#consent-banner-settings input[type=\"checkbox\"]:checked:not(:disabled)","#consent-banner-settings a[href=\"#save\"]","#consent-banner-modal, #consent-banner-settings","#cms-web-consent-modal","#cms-web-consent-root #cms-web-consent-modal","#cms-web-consent-modal [data-cy=consent-agree-necessary]","tlnk_cwc=necessary_cookies=true","marketing_cookies=true","#tarteaucitronRoot","#tarteaucitronAllDenied2","#tarteaucitronCloseAlert",".dsgvoaio-checkbox",".dsgvoaio-checkbox > input:checked","#tarteaucitronPersonalize","#tarteaucitronAllDenied","#tarteaucitronClosePanel","#taunton-user-consent__overlay","#taunton-user-consent__overlay:not([aria-hidden=true])","#taunton-user-consent__toolbar input[type=checkbox]:checked","#taunton-user-consent__toolbar button[type=submit]","taunton_user_consent_submitted=true","#tccCmpAlert","xpath///span[contains(.,'Accetta solo cookie necessari')]","#__tealiumGDPRecModal,#__tealiumGDPRcpPrefs,#__tealiumImplicitmodal,#consent-layer","#__tealiumGDPRecModal *,#__tealiumGDPRcpPrefs *,#__tealiumImplicitmodal *","#__tealiumGDPRecModal #rejectAll,#__tealiumGDPRcpPrefs #preferences_prompt_reject_all_submit","#__tealiumGDPRecModal,#__tealiumGDPRcpPrefs,#__tealiumImplicitmodal","#cm-acceptNone,.js-accept-essential-cookies,#continueWithoutAccepting,#no_consent,#consent_prompt_decline,#teal-decline-consent,#deny_full_submit_1","#__tealiumGDPRecModal,#__tealiumGDPRcpPrefs > *","div[data-cookie-consent]:has(> button[data-cookie-consent-close])","div[data-cookie-consent] > button[data-cookie-consent-close]","#termly-code-snippet-support","#termly-code-snippet-support div","[data-tid=\"banner-decline\"]",".t-preference-button,[data-testid=\"preferences-link\"]",".t-declineAllButton",".t-preference-modal input[type=checkbox][checked]:not([disabled])",".t-saveButton",".termsfeed-com---nb",".freeprivacypolicy-com---nb",".iwt-com---nb",".termsfeed-com---nb,.freeprivacypolicy-com---nb,.iwt-com---nb",".cc-nb-reject",".cc-nb-changep","input[cookie_consent_toggler=\"true\"]","input[cookie_consent_toggler=\"true\"]:checked",".cc-cp-foot-save",".cc_dialog.cc_css_reboot,.cc_overlay_lock",".cc_dialog.cc_css_reboot",".cc_dialog.cc_css_reboot button.cc_b_cp:last-of-type",".cookie-consent-preferences-dialog .cc_cp_f_save button","#reject-all","#privacy-test-page-cmp-test","#privacy-test-page-cmp-test-prehide","#privacy-test-page-cmp-test-banner","#tiGDPRecModal,#tiGDPRcpPrefs","#tiGDPRecModal #consent_pref_center","#tiGDPRecModal .privacy_prompt","#consent_pref_center","#tiGDPRcpPrefs .privacy_prompt","#tiGDPRcpPrefs input.cookie-custom-checkbox:checked","#preferences_prompt_submit","c1:0%7Cc3:0%7Cc6:0%7Cc7:0",".tna-cookie-banner",".tna-cookie-banner button[value=\"reject\"]",".tna-cookie-banner__message--prompt button[value=\"reject\"]",".tna-cookie-banner__message--rejected button[value=\"close\"]","cookie_preferences_set=true","%22usage%22%3Afalse","#cookie-banner.visible","#cookie-banner .cookie-banner__container [data-cookie-preferences-button]","#cookie-banner.visible .cookie-banner__container","#ensModalWrapper","#cookie-banner.visible [data-cookie-preferences-button]","#ensModalWrapper #ensSave","#consentModalOverlay","#ensModalWrapper[tabindex]","#ensModalWrapper .ensCheckbox:checked:not(:disabled):not(#EssentialCookiesSlide)","ENSIGHTEN_PRIVACY_TargetingCookies=0",".tp-dialog.cookie-dialog",".tp-cookie-banner",".tp-dialog.cookie-dialog, :not(.tp-cookie-banner-tpl) > .tp-cookie-banner .show-cookie-dialog, #tp-cookie-banner > .tp-cookie-banner + .el-dialog__wrapper",".tp-dialog.cookie-dialog button",":not(.tp-cookie-banner-tpl) > .tp-cookie-banner .show-cookie-dialog","#tp-cookie-banner > .tp-cookie-banner .tp-cookie-button-box","#tp-cookie-banner > .tp-cookie-banner .tp-cookie-button-box .el-button--default","#tp-cookie-banner > .el-dialog__wrapper","#tp-cookie-banner > .el-dialog__wrapper .el-dialog__footer","#tp-cookie-banner > .el-dialog__wrapper .el-dialog__footer button.is-plain:first-child",".tp-dialog.cookie-dialog .tp-dialog-box",".tp-dialog-box .tp-cookie-opt-out",".tp-dialog-box .checkbox.clickable.checked",".tp-dialog-box .tp-cookie-save","_privacy_base=1","_privacy_marketing=1",".my-cookie-wrapper.cc-window",".my-cookie-wrapper [aria-describedby=\"cookieconsent:desc\"] .cc-reject-all",".my-cookie-wrapper:not(.cc-invisible) [aria-describedby=\"cookieconsent:desc\"] .cc-reject-all","cookieconsent_dismissed1=reject_all","div.aem-page > div[class^=\"CookiesAlert_cookiesAlert__\"]","#transcend-consent-manager","dialog [data-testid=\"cookieBannerV2\"]","[data-testid=\"cookieBannerV2.rejectLink\"]","cookieConsentChoices=functional:true|analytics:false|marketing:false","[class^=\"app_gdpr--\"] button","[class^=\"app_gdpr--\"] div > button:first-of-type:nth-last-of-type(2)","[class^=\"app_gdpr--\"] div > button:nth-of-type(2):nth-last-of-type(2)","tt_cons_addtl=","pubConsent=",".trillian-cookie-consent-banner",".trillian-cookie-consent-banner .tpc2-reject-all","t_privacy_confirmed=true","#truendo_container .tru_cookie-dialog_wrapper",".tru_cookie-dialog_accept-only",".tru_cookie-dialog_accept-only .tru_cookie-dialog_message a[href='']",".tru_cookie-dialog_wrapper [data-cy=banner-options-btn], .tru_cookie-dialog_wrapper [data-cy=optionsBtn], .tru_cookie-dialog_wrapper #tru_options_btn","#truendo_container [data-cy=action-button-necessary]","\"adsPermitted\":false",".T360PurposeOverviewBanner",".T360PurposeOverviewBanner :is(.T360_Banner_Reject, .T360Banner_Reject)","_trust360_=",".truste_popframe.trustarc_newcm_container","cmapi_cookie_privacy=permit 1","cmapi_cookie_privacy=permit 1,2","#tc-privacy-wrapper","#tc-privacy-wrapper > [id$=_tc_privacy]","#truyo-consent-module","#truyo-cookieBarContent","button#declineAllCookieButton",".react-cookie-policy",".react-cookie-policy #cookie-policy","xpath///div[@class='react-cookie-policy']//button[contains(., 'Cookie settings')]","button[role='switch']","xpath///li[contains(., 'Tracking')]//button[@role='switch'][@aria-checked='true']","xpath///li[contains(., 'Advertising')]//button[@role='switch'][@aria-checked='true']","xpath///button[contains(., 'Save and close')]","trybe_cookies_consent_tracking=false","#cookie-onetrust-show-info","#cookie-onetrust-only-necessary","#onetrust-pc-sdk","#onetrust-pc-sdk .ot-pc-refuse-all-handler","#onetrust-pc-sdk input.category-switch-handler:checked","#onetrust-pc-sdk .save-preference-btn-handler","OptanonAlertBoxClosed",".box-cookieterms",".box-cookieterms[data-cookieterms-cookie]","body:not(.cookieterms-hidden) .box-cookieterms",".box-cookieterms [data-cookieterms-customize]",".box-cookieterms-settings",".box-cookieterms input[data-cookieterms-group]:checked:not([disabled])",".box-cookieterms [data-cookieterms-save]",".box-cookieterms [data-cookieterms-decline]","\"analytics\":false","iframe.tmblr-iframe--gdpr-banner","[x-data^='cookieNotice('] > .fixed","[x-data^='cookieNotice('][x-data*='tv2reg_cookie_consent']","[x-data^='cookieNotice('] button[\\@click='acceptNecessary'], [x-data^='cookieNotice('] button[x-on\\:click='acceptNecessary']","\"handle\":\"marketing\",\"value\":false","#twcc__mechanism","#twcc__mechanism .twcc__notice","#twcc__decline-button","twCookieConsent=",".cookie-notify:has(a[href*=\"cookies_policy\"]) > button.btn, .cookies-policy-block:has(a[href*=\"cookies_policy\"]) > button.btn, .header__cookie:has(a[href*=\"cookies_policy\"]) > button.btn","#js-cookieconsent","#js-cookieconsent [data-cookieconsent-accept-none]","CookieConsent=mandatory","#cookieBanner #manage[data-bs-target='#cookieModalSettings']","#cookieBanner .modal-content","#cookieBanner #manage","#cookieModalSettings form button[type=submit]","#cookieModalSettings form input[type=checkbox]:checked","#cookieModalSettings .modal-content",".u-cookie-frame, .modal:has([data-attr='btn-reject-cookies'])",".u-cookie-frame [data-attr='btn-reject-cookies'], .modal [data-attr='btn-reject-cookies']","dialog.cookie-policy","dialog.cookie-policy header","xpath///*[@id=\"modal\"]/div/header","dialog header","button.js-manage","xpath///*[@id=\"cookie-policy-content\"]/p[4]/button[2]","dialog.cookie-policy .p-switch__input:checked","dialog.cookie-policy .js-save-preferences","xpath///*[@id=\"modal\"]/div/button","_cookies_accepted=essential","#ucookie-container","#ucookie-container #ucookie-decline-button","#politique_confidentialite","#politique_confidentialite #cookies_settings","#cookie_settings a.refuse","UFT_cookie_notice_accepted=%5B%5D","#catapult-cookie-bar",".has-cookie-bar #catapult-cookie-bar","catAccCookies",".cookie-manager > #cookiebanner","#p-cookie-banner",".cookie-manager #cookiebanner #rejectall, #p-cookie-banner #p-cookie-banner__button--reject",".cookie-manager > #cookiebanner, #p-cookie-banner","uk-parliament.cookie-policy=eyJhbmFseXRpY3MiOmZhbHNl",".cookie-notice-advanced",".cookie-notice-advanced .cookie-bar #cookie-save",".cookie-notice-advanced .cookie-bar",".cookie-notice-advanced input:is(#social-cookies, #advertisement-cookies):checked",".cookie-notice-advanced #cookie-save","#avisoCookie.msgCookies",".modal #chRendimiento","#avisoCookie a[data-target^=\"#\"], #avisoCookie a.modal-trigger",".modal-footer button[onclick*=\"chRendimiento\"]",".modal #chRendimiento:checked","aceptarCookies=true","aceptarGoogleAnalytics=true","#cookieControlWrapper","#cookieControlWrapper #cookieControlBannerManage","#cookieControlWrapper #cookieControlBanner","#cookieControlBannerContent a[onclick*=unicityCookiesRejectAll]","#cookieControlBannerContent a[onclick*=unicityCookiesManage]","#cookieControlBannerManage","#cookieControlBannerManage input[type=checkbox]:checked:not(:disabled)","#cookieControlBannerManage a[onclick*=unicityCookiesSave]","uni_cookies=0,0,0,0","#cookieDisclaimer.cookieDisc","#cpra_banner_wrapper","#cookieDisclaimer a[onclick*=\"handleUSPrivacyAction('reject')\"], #cpra_banner_wrapper #cpra_btn_reject, #userConsentForAdsPopup #allowButton, #gdprPopup #consent_dialog_allow","#cookieDisclaimer, #cpra_banner_wrapper, #userConsentForAdsPopup","#gdprPopup-popup.ui-popup-active","#cookieDisclaimer, #cpra_banner_wrapper","#cookieDisclaimer a[onclick*=\"handleUSPrivacyAction('reject')\"], #cpra_banner_wrapper #cpra_btn_reject","#userConsentForAdsPopup","#gdprPopup a[data-rel=\"back\"]","usprivacy=1YYN",".upcc-cookie-widget",".upcc-cookie-widget .upcc-cookie-reject-all",".upcc-cookie-widget .js-upcc-view-upcc-cookie-options",".upcc-cookie-modal-container .upcc-cookie-reject-all",".upcc-cookie-widget, .upcc-cookie-modal-container","up-cookie-consent=true","up-cookie-consent-options=[\"strictly_necessary\"]","#usercentrics-root,#usercentrics-cmp-ui","#usercentrics-cmp-ui","#usercentrics-root","#cookieconsent-window[aria-describedby=\"cookieconsent-desc\"]","#cookieconsent-window[aria-describedby=\"cookieconsent-desc\"] #cookieconsent-dismiss","#cookieconsent-window","#cookie-banner[data-once~='vdg-cookies-block']","#cookie-banner__config","#cookie-banner__reject","%22analytics%22:false","#cookie-bar-modal[x-data^=\"initCookieBar\"]",".cookie-bar-wrapper:has(.allow-only-functional-cookie)",":is([x-data^=\"initCookieBar\"], .cookie-bar-wrapper) .allow-only-functional-cookie",":is([x-data^=\"initCookieBar\"], .cookie-bar-wrapper.active) .allow-only-functional-cookie","#cookie_consent:has(#cookie_consent_details)","#cookie_consent #cookie_consent_details :is(#functional-cookie-accept, .functional-button)","#cookie_consent #cookie_consent_summary","#cookie_consent_details :is(#functional-cookie-accept, .functional-button)","cookieconsent_status=accept_functional",".js-simple-accept-view .js-accept-basic","#form-purposes input[name=\"CookiePurposes\"]",".js-simple-accept-view .js-show-purposes","#form-purposes .js-save","#form-purposes input[name=\"CookiePurposes\"]:checked:not([disabled])","[data-slot=\"dialog-content\"] a[href*=\"vivenu.com/dataprivacy\"]","[data-slot=\"dialog-content\"]:has(a[href*=\"vivenu.com/dataprivacy\"]) button:nth-of-type(2)","#vcm-v-banner-sdk","#vcm-v-mask-sdk","#vcm-v-consent-sdk #vcm-v-banner-sdk","#vcm-v-group-reject","#vcm-v-close-btn",".consent-overlay","div.consent[role=dialog]","div.consent[role=dialog] .consent-main-buttons .consent-decline-all","PrivacyPolicyOptOut","UsageAnalysisConsent=yes","#bottom-cookies","#bottom-cookies.bottom-cookies-modal #openCookiesSettings","#openCookiesSettings","#cookiesModal #saveSelectedCookies","#cookiesForm input[type=checkbox]:checked",".cookie.cookie__floating",".cookie.cookie__bar",".cookie__floating__buttons__button--accept, .cookie__bar__buttons__button--accept",".cookie.cookie__floating, .cookie.cookie__bar",".cookie__floating__buttons__button--decline, .cookie__bar__buttons__button--decline",".Cookie:has(> .Cookie__content + .Cookie__buttons)",".Cookie > .Cookie__content + .Cookie__buttons",".Cookie > .Cookie__buttons > button.Cookie__button--decline","#cookie-statement","#cookie-statement [onclick*=turnOffCookieStatement]","turn_off_cookie_statement=1",".warning.warning--active:has(.warning__apply)",".warning:has(.warning__text) .warning__apply","#cookie-notice:has(.btn-configure)","#cookie-notice .btn-configure","#modal_cookie-consent","#modal_cookie-consent input.cookie-toggle:checked:not(:disabled)",".cookie_preferences .modal-footer button.fill-primary","%22ConsentAnalytical%22%3Afalse","%22ConsentAdvertising%22%3Afalse","#modal-test-id-consent-modal .consent-description-container","#modal-test-id-consent-modal .modal-buttons button:nth-of-type(2)","#modal-test-id-consent-modal .modal-buttons","#modal-test-id-consent-modal .modal-buttons button:nth-of-type(3)","#modal-test-id-consent-modal .consent-description-container button:nth-of-type(2)","#modal-test-id-consent-modal","anonymousConsentElections=","dialog#ltp-dialog, [id=\"id/ltp\"]","iframe[id^=\"ngxFrame\"][data-src]","dialog#ltp-dialog[open], [id=\"id/ltp/banner\"]","dialog#ltp-dialog","[id=\"id/ltp\"]",".fs-cc-components,[fs-cc=banner]","script[src*=\"@finsweet/cookie-consent\"]",".fs-cc-components,[fs-cc=banner] [fs-cc=allow]","[fs-cc=banner] [fs-cc=deny]","[fs-cc=banner]","fs-cc","#wl-cc-box","#wl-cc-backdrop","#wl-cc-box #wl-cc-reject","#wl-cc-cats:not(.wl-cc-exp)","wl_cc_consent=%7B%22necessary%22%3Atrue%2C%22analytics%22%3Afalse%2C%22marketing%22%3Afalse","#cookieNotice","#cookieNotice #cookieNoticeDeclineCloser","#cookieNotice #cookiesTracking:checked","#cookieNotice #cookiesTracking","#cookieNotice #loadExternRessources:checked","#cookieNotice #loadExternRessources","#cookieNoticeDeclineCloser","allowTracking=0",".ws_useragreement4alls","[onclick^='ws_agreementcookies_set'], [onclick*='wsConsentDefault']",":has(> .ws_useragreement4alls)","[class*='ws_useragreementcgc_']:checked","[class*='ws_useragreement_optin_']:checked","[onclick*='wsConsentDefault']","[onclick^='ws_agreementcookies_set']","websale_useragreement=",".wcc-overlay,.wcc-consent-container",".wcc-consent-container",".wcc-consent-container [data-tag=reject-button]",".wcc-consent-container [data-tag=donotsell-button]",".wcc-modal-open [data-tag=optout-option-toggle]",".wcc-modal-open [data-tag=optout-option-toggle]:not(:checked)",".wcc-modal-open [data-tag=optout-confirm-button]",".wcc-consent-container [data-tag=settings-button]",".wcc-modal-open [data-tag=detail-save-button],.wcc-consent-bar-expand [data-tag=detail-save-button]",".wcc-modal-open [data-tag=detail-category-toggle] input:checked,.wcc-consent-bar-expand [data-tag=detail-category-toggle] input:checked","action:yes","#cookies-policy form[data-cookie-action='accept.all']","#cookies-policy form[data-cookie-action='accept.all'] button","#cookies-policy form[data-cookie-action='accept.essentials'] button","#cookies-policy .cookies__btn--customize","#cookies-policy form.cookies__customize .cookiesBtn__link","#cookies-policy form.cookies__customize input[type='checkbox']:checked:not([value='essentials'])","[data-global-privacy-control-banner]","[data-global-privacy-control-banner] > button",".mw-cookiewarning-container","[data-gtm-consent-modal]","[data-gtm-consent-modal].gtm-consent__modal--show","[data-gtm-consent-modal] [data-gtm-consent-close]","[data-gtm-consent-modal] [data-gtm-consent-toggle]","[data-gtm-consent-modal] [data-gtm-consent-details-section]","[data-gtm-consent-modal] [data-gtm-consent-types-form] input[type=checkbox]:checked:not(:disabled)","[data-gtm-consent-modal] [data-gtm-consent-submit]","\"analytics_storage\":false","\"ad_storage\":false","div[role=dialog][aria-modal=true][aria-label*='WP']","[data-comp-type=cookie-banner-root-wix],[data-hook=ccsu-banner-wrapper],[data-comp-type=cookie-banner-root-uou]","[data-comp-type=cookie-banner-root-uou]","[data-hook=consent-banner-decline-all-button]","[data-hook=consent-banner-settings-button]","[data-hook=consent-banner-settings-save-button]","[data-hook=consent-banner-section-toggle-input]:checked:not(:disabled)","[data-hook=ccsu-banner-decline-all]","[data-hook=ccsu-banner-wrapper]",".wccom-comp-privacy-banner .wccom-privacy-banner",".wccom-privacy-banner__content-buttons button.is-style-secondary:has(+ button.is-style-secondary)",".wccom-privacy-banner__content-buttons button.is-style-secondary:not([disabled]):has(+ button.is-style-secondary)",".wccom-privacy-banner__content-buttons button.is-style-secondary:not([disabled]):has(+ button.is-style-primary)",".wccom-modal__footer button.is-style-primary",".wccom-customize-privacy-checkbox input[type=checkbox]:checked:not([disabled])",".wccom-modal__footer button.is-style-primary:not([disabled])","wccom_cookie_consent_analytics=denied","#cmp-app-container","#cmp-app-container iframe","[data-automation-id=\"legalNotice\"]","[data-automation-id=\"legalNoticeDeclineButton\"]","enablePrivacyTracking=false","#cookieconsentpopup.lp__cookie_tooltip",".privacy-widget:has(> button.accept-consent)","#cookieconsentpopup.lp__cookie_tooltip, .privacy-widget > button.accept-consent","#cookieconsentpopup.lp__cookie_tooltip, .privacy-widget:has(> button.accept-consent)","#cookieconsentpopup .accept-consent, .privacy-widget > button.accept-consent","consent_cookie=1","#gdpr-cookie-consent-bar","#gdpr-cookie-consent-bar #cookie_action_reject","wpl_viewed_cookie=no",".sp-dsgvo",".sp-dsgvo.sp-dsgvo-popup-overlay",".sp-dsgvo-popup-overlay .sp-dsgvo-privacy-btn-accept-nothing",".sp-dsgvo-popup-overlay .sp-dsgvo-popup-close","integrations%22%3A%5B%5D",".wpcc-container",".wpcc-container .wpcc-message","#wpconsent-root","#wpconsent-container","wpconsent_preferences=","#consent-container","#consent_modal_backdrop","#consent-container #consent-buttonConfirm","#consent-container #consent-linkCustomConsent","#consent-container #consent-buttonReject","#consent-container #consent-buttonSaveChoices","#consent-container input.consent-checkbox:checked:not(:disabled)","#modal-privacy-settings button[data-grant=\"selected\"]","#modal-privacy-settings input[name=\"analytics\"]:checked, #modal-privacy-settings input[name=\"ad\"]:checked","ad_storage=denied:analytics_storage=denied",".notice--cookieAdvanced",".js-notice.notice--cookieAdvanced #cookieConsentConfig",".js-notice.notice--cookieAdvanced",".notice--cookieAdvanced a[href*=\"reject=1\"]",".notice--cookieAdvanced [data-xf-click=\"toggle\"][data-target=\"#cookieConsentConfig\"]:not(.is-active)","#cookieConsentConfig button[type=\"submit\"]","#cookieConsentConfig input[name^=\"consent[\"]:checked","_consent=%5B%5D",".cookie_warn",".cookie_warn .cookie_warn_inner","#cookies-use-alert",".disclaimer-opened #disclaimer-reject_cookies",".disclaimer-opened #disclaimer-cookies","#disclaimer-reject_cookies","#gdpr-popup-v3-button-mandatory","#yle-consent-sdk-container .ycd-banner","#yle-consent-sdk-container button[name=accept-necessary-consents]","tp-yt-iron-overlay-backdrop.opened","ytd-consent-bump-v2-lightbox","ytd-consent-bump-v2-lightbox tp-yt-paper-dialog","ytd-consent-bump-v2-lightbox tp-yt-paper-dialog a[href^=\"https://consent.youtube.com/\"]","ytd-consent-bump-v2-lightbox .eom-buttons .eom-button-row:first-child ytd-button-renderer:first-child #button,ytd-consent-bump-v2-lightbox .eom-buttons .eom-button-row:first-child ytd-button-renderer:first-child button",".consent-bump-v2-lightbox","ytm-consent-bump-v2-renderer","ytm-consent-bump-v2-renderer .privacy-terms + .one-col-dialog-buttons c3-material-button:nth-child(2) button, ytm-consent-bump-v2-renderer .privacy-terms + .one-col-dialog-buttons ytm-button-renderer:nth-child(2) button",".zbottom-cp-container",".zbottom-cp-container .zbc-cta-accept",".zbottom-cp-container .zbc-cta-ignore button",".zbottom-cp-container .zbc-manage-cta",".zbc-main .zbc-cta-se",".zbc-main .ctog-container.ctog-active:not(.ctog-no)",".cookiewarning:has(> button.cookiewarning_yes.close-button)",".cookiewarning > button.cookiewarning_yes.close-button",".cookiewarning",".c-cookies-notification-banner",".c-cookies-notification-banner .c-notification-banner__close-button button",".c-cookies-notification-banner .c-notification-banner--open","_acceptCookies=true","#sicredi-cookies-root .banner-container","#sicredi-cookies-root","#sicredi-cookies-root [data-testid=\"banner\"]","#sicredi-cookies-root [data-testid=\"management-cookies-button\"]","#sicredi-cookies-root [data-testid=\"reject-config-button\"]","body > div#iubenda-cs-banner > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(5):not([id]) > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","body > div#ds-cookie-consent-banner > div:not([id]) > div:not([id]) > button:nth-child(4)#reject_optional_cookies","body > div#banner-0 > div:nth-child(1)#grouped-pageload-Banner > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:nth-child(4):not([id]) > button#cookie_all_reject","body > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2)#cookie_all_reject","body#moneyinvesting > div#top > div#content > div:nth-child(4):not([id]) > a:nth-child(11):not([id])","body > div#app > div#app > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > div:not([id]) > button:nth-child(1):not([id]) > div:not([id])","#CybotCookiebotDialog","#CybotCookiebotDialog #CybotCookiebotDialogBodyButtonDecline","#CybotCookiebotDialogBodyButtonDecline","marketing:false","#ccpa_consent_banner #decline_cookies_button",".ecoPrivacyMain .ecoPrivacyButton",".ecoPrivacyMain .ecoPrivacyButton:not([disabled])","#dashboard #decline-text","#app > div[role=alertdialog]","#react-root div[role=alertdialog]","#app > div[role=alertdialog] button .btn-text, #react-root div[role=alertdialog] button .btn-text","#app > div[role=alertdialog], #react-root div[role=alertdialog]","div[role=alertdialog] button:has(.btn-text) + button:has(.btn-text), div[role=alertdialog] > button:has(.btn-text)","pref=%7B%22t%22%3A%22","%22m%22%3Afalse%7D","#overlay.cmp","#overlay[role=dialog]","#deny","#edit-purpose-settings","#save-purpose-settings","ui_cid=OPTOUT","#consentui #buttons .btn.amber","#consentui #buttons .btn.red","#consentui.screen_2 #filters","#consentui #filters input[type=checkbox]:checked","#consentui.screen_2 #buttons .btn.green","#consentManagerButtons .entryPage .settings","#consentManagerEntryPage","#consentManagerButtons .entryPage .declineAll","#consentManagerSettingsPage","#consentManagerButtons .otherPages .declineAll","#consent #btn-accept-necessary","#consent-dialog #btn-accept-necessary","#save-all-pur","#reminder",".wd-cookie-banner.x-cookie-open",".wd-cookie-banner",".wd-cookie-banner.x-cookie-open .wd-cookie-banner__header__close",".cookie-disclaimer a[href*='cprefs=change'], #myModal #cookieprefs",".cookie-disclaimer, #myModal #cookieprefs","#myModal #cookieprefs","#cookieprefs input[type=checkbox]:checked","#cookieprefs input[type=submit]",".cookie-disclaimer a[href*='cprefs=change']","adc-cookie-banner","cookie_banner=closed","[data-testid=\"cookies_reject\"]","#__next > div:has(> p > a[href*='cookie-policy'])","xpath///div[@id='__next']/div[h2[normalize-space(.)='Cookies on this website']]","xpath///div[@id='__next']/div[h2[normalize-space(.)='Cookies on this website']]//button[contains(., 'do not use analytics cookies')]","#cookie-consent-banner #cookie-consent-accept","#cookie-consent-accept","cookie-consent=1","form.cookieprompt","#cookiebar .cookies-settings, form.cookieprompt .cookies-settings","form.cookieprompt .cookies-settings","form.cookiepage .cookies-save","form.cookiepage input.tracking-cookies:checked","form.cookiepage input.tracking-cookies","#cookiebar .cookies-settings","#cookiebar .cookies-save","#cookiebar input.tracking-cookies:checked","#cookiebar input.tracking-cookies","eyeo-ga-opt-out=true",".overlay-footer",".overlay-footer .btn-area-footer",".fullpageCover",".fullpageCover a[href*='/go/page/privacy.html']",".fullpageCover div.rounded-full:nth-child(2)","#popup_cookies","#popup_cookies .boton_cookies","#cookies_consent_div","#popup_content.cookies_consent_div .config_cookies","#popup_content #configurar_cookies","#popup_content .cookie_button:not(.cookies_tecnicas) input[type=checkbox]:checked","#popup_content .not_explanation.aceptar_cokies","#cookiebar .cookiebar-confirm[data-accept=cookiebar]","[data-testid=\"main-cookies-banner-container\"]","[data-testid=\"main-cookies-banner-container\"] section > div > div:nth-child(2) > div:nth-child(2) > button","#cookieBarRGPDPop","#cookieBarRGPDOverlay","#cookieBarRGPDPop a[href*='loadParam']","#cookieBarRGPDPopContent [data-cookiebarrgpd='0']","#cookieBarRGPDPop a[href*='valideChoix']","cookieBarRGPDpublicite\":0","#gdpr-new-container","#gdpr-new-container,#voyager-gdpr > div,#voyager-gdpr-2025 > div > div > button","#voyager-gdpr > div","#voyager-gdpr > div > div > button:nth-child(2)","#voyager-gdpr-2025 > div > div > button","#voyager-gdpr-2025 > div > div > button:nth-of-type(3)","#voyager-gdpr-2025 > div > div > button:nth-of-type(2)","#voyager-gdpr-2025 > div > div > button:last-of-type","#voyager-gdpr-2025 > div > div > div > button:last-of-type","#gdpr-new-container button:nth-of-type(3)","#gdpr-new-container button:nth-of-type(2)","#gdpr-new-container button:first-of-type","#voyager-gdpr-2025","#voyager-gdpr-2025 button:last-of-type",".cookie-message",".cookie-message .cookie-agree",".consent-dialog-positioner","[data-test=\"consent-bar\"] [data-test=\"consent-bar-necessary\"]","[data-test=\"consent-bar\"]","#kvkk","#kvkk a.onayliyor","#banner","#banner #bannerFooter music-button","#banner #bannerFooter",".cookie-menu.js-cookie-banner",".cookie-menu.js-cookie-banner .js-cookie-banner-close","apaycnst-mktg=true","#cookie-agreement","#cookie-agreement .dismiss","#a69-cookie-banner","#a69-cookie-banner #a69-cookie-manage","#a69-cookie-manage","#a69-cookie-modal","#a69-cookie-analytics:checked","#a69-cookie-save","a69_cookie_preferences=%7B%22analytics%22%3Afalse",".privacy-popup",".privacy-popup .privacy-popup__toolbar",".privacy-popup__toolbar button:last-child","#arb-cookie-banner-section","#arb-cookie-banner-section button","#arb-cookie-banner-section button:first-of-type","xpath///div[@role='dialog'][.//h2[normalize-space(.)='This website uses cookies']]","xpath///div[@role='dialog'][.//h2[normalize-space(.)='This website uses cookies']]//button[normalize-space(.)='Manage Cookies']","[role='dialog'] button[role='switch']#advertising","[role='dialog'] button[role='switch'][aria-checked='true']","xpath///div[@role='dialog'][.//button[@role='switch']]//button[normalize-space(.)='Save Preferences']","\"advertising\":false",".c-mp > .c-mp-n",".c-mp > .c-mp-n .cn-buttons > .cm-btn-secondary",".c-mp .cm-klaro .cm-footer-buttons .cn-buttons > .cm-btn-secondary:first-child","%22google-ads%22%3Afalse","#cookiePolicy","#cookiePolicy #cookiebar-btn","cookie policy accepted=","#AcceptCookies2 #MrktConfirm","#AcceptCookies","#AcceptCookies input[onclick*=AcceptCookies2]","#AcceptCookies2","#AcceptCookies2 input[type=checkbox]:checked","#AcceptCookies2 input[onclick*=SetCookie]","MrktConfirm=false","#footer-container ~ div","#footer-container > div","#gpc-banner-container","\"consent\":\"d\"","form.test-cookie-consent","form.test-cookie-consent [data-cookie-consent-target=\"screen1\"]","form.test-cookie-consent [data-action=\"cookie-consent#showSettings\"]","form.test-cookie-consent [data-cookie-consent-target=\"screen2\"] [data-action=\"cookie-consent#rejectAll\"]","%22ad_storage%22%3Afalse","body > div#shopify-section-popups > div:nth-child(1):not([id]) > modal-box#modal-popups-0 > div:nth-child(1):not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","body > div#cookieNotice > span:not([id])","body > div#cookieAreaBase > div#cookieArea > p:nth-child(1):not([id]) > a:nth-child(3):not([id])","body > div:not([id]) > div:nth-child(4):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:not([id]) > span:nth-child(1):not([id]) > div:nth-child(5):not([id]) > button:nth-child(2):not([id])","body > div#cookie-banner-deezer > div#gdpr-dir-tag > div:not([id])[data-testid=\"cookie-banner\"] > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button#gdpr-btn-refuse-all[data-testid=\"gdpr-btn-refuse-all\"]","body:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","#cookiesPortletDiv","#cookiesPortletDiv .cookie-buttons","#cookiesPortletDiv button[aria-label='Only Mandatory']","body > div#portal-cookie-banner > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2)#portal-cookie-banner__wrapper > aside#portal-cookie-banner__content > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div#messages > div:nth-child(1)#shopify-section-cookie-banner > section#shopify-section-cookie-banner > div:nth-child(1):not([id]) > button:nth-child(2):not([id])","body > form#trackingConsent > button:nth-child(2):not([id])","body:not([id]) > div#cookieConsent > div:nth-child(2):not([id]) > a:nth-child(3):not([id])","body > div#___gatsby > div:nth-child(1)#gatsby-focus-wrapper > div:nth-child(3):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(1):not([id]) > button:not([id])","body > div:not([id]) > div:not([id]) > div:nth-child(1):not([id]) > div#c-cookiebanner > section:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(4):not([id]) > p:nth-child(1):not([id]) > button:not([id])","body > div#frame-modals > div:not([id]) > div:nth-child(2):not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","body > div#message-banner > div:not([id]) > div:nth-child(2):not([id]) > button:not([id])","body > div#cookiemodal > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > div:nth-child(5)#footer-cookie-buttons > a:nth-child(2)#footer-cookie-close","body > div#notice-cookie-block > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:not([id])","body > main:not([id]) > div:nth-child(1):not([id]) > div:not([id]) > button:nth-child(2):not([id])","body:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > div:nth-child(1):not([id]) > button:nth-child(2):not([id])","body > hathi-cookie-consent-banner:not([id]) > div:nth-child(2):not([id]) > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div#root > div:nth-child(3):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:nth-child(1):not([id]) > div:nth-child(1):not([id]) > button:not([id])","body > div#wrapwrap > div:nth-child(5)#website_cookies_bar > div:not([id]) > div:not([id]) > div:not([id]) > section:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > a:nth-child(1)#cookie-banner-essential","body > aside:not([id]) > div:nth-child(2)#cookie-consent-modal > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > a:nth-child(3):not([id])","body:not([id]) > div#cookieConsentBanner > div#cookieConsentContent > button:nth-child(4)#closeConsentBanner","body:not([id]) > div#cookies-modal > div:nth-child(2)#consent-modal > div:not([id]) > div:nth-child(3):not([id]) > button:nth-child(1):not([id]) > span#consent-modal-refuse","body > div#tna-cookie-prompt-banner > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2)#reject-cookie","body > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > div:not([id]) > button:not([id])","body > div:not([id]) > aside#cmp-banner > form:not([id]) > div:nth-child(4):not([id]) > section:not([id]) > div:not([id]) > button:nth-child(1)#cmp-deny-all","body > div#consent_manager-background > div:nth-child(1)#consent_manager-wrapper > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2)#consent_manager-accept-none","body > div#ampsandConsentElement > div:nth-child(1):not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(3):not([id])","body > section#cookie-consent > div:not([id]) > form:nth-child(3):not([id]) > div:nth-child(5):not([id]) > button:nth-child(1):not([id])","body > div:not([id]) > div#cookie-banner > div:nth-child(2):not([id]) > button:nth-child(2)#cookie-banner-reject","body > privacy-banner:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id]) > span:not([id])","body > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div#cookieconsent > div#cookieconsent-bar > div:nth-child(3):not([id]) > a:nth-child(2)#decline","body > header#header > div:nth-child(1)#CookiesConsent > div:not([id]) > div:nth-child(2):not([id]) > form:nth-child(2):not([id]) > div:nth-child(5):not([id]) > button:not([id])[data-testid=\"AcceptRequiredCookies\"]","body > section#cookie-policy > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","body > div#__next > div:nth-child(3):not([id]) > dialog:nth-child(2):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div#cookies-banner > div:not([id]) > div:nth-child(3):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:nth-child(1):not([id])[data-testid=\"privacy-banner\"] > div:nth-child(2):not([id]) > div:nth-child(3):not([id]) > button:nth-child(2)#react-aria491930105-\\:r29\\:[data-testid=\"privacy-banner-decline-all-btn-desktop\"]","body > footer:not([id]) > div:nth-child(2):not([id]) > cookie-notice:nth-child(1):not([id]) > div#cookie-notice > div:not([id]) > div#cookie-notice-inner > div:nth-child(2):not([id]) > div:not([id]) > div:nth-child(1):not([id]) > button#cookie-notice-decline","body > div:not([id]) > div:nth-child(1)#consent-manager > footer:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div#tc-privacy-wrapper > div#footer_tc_privacy > div:nth-child(2)#footer_tc_privacy_container_button > button:nth-child(2)#footer_tc_privacy_button_2","body > div#c-pop > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(3)#ctl07_declinebtn","body > div#gdrp-cookieoverlay > div:nth-child(3)#cs2gdpr-cookiebanner > div:not([id]) > div:nth-child(3):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button#btn-accept-required-banner","body > div#seeGdprCookieConsent > div:not([id]) > p:nth-child(2):not([id]) > a:nth-child(2)#seeGdprReject","body > div#cookieman-modal > div:not([id]) > div:not([id]) > div:not([id]) > button:nth-child(6):not([id])","body > div#c20343 > div:nth-child(1)#ikanos-privacy-cookielayer > div:nth-child(2):not([id]) > form:not([id]) > div:not([id]) > div:nth-child(1):not([id]) > div:nth-child(2):not([id]) > div:not([id]) > button:nth-child(2):not([id])","body > dialog#ai-hinweis > div:nth-child(1):not([id]) > div:nth-child(3):not([id]) > div:nth-child(3):not([id]) > center:not([id]) > button:nth-child(1)#policy_notwendig","body > aside:not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","body > div#cookiebanner-body > div:nth-child(1)#cookiebanner > div:nth-child(2):not([id]) > div:not([id]) > div:not([id]) > div:nth-child(1):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > a:not([id])","body > div#app > div:nth-child(1)#header > div:nth-child(2)#cookie_banner > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","body > div#__nuxt > div#__layout > div#app > div:nth-child(6):not([id]) > div:nth-child(2):not([id]) > div:not([id]) > button:nth-child(1):not([id])","body > div:not([id]) > div:nth-child(2):not([id]) > div:not([id]) > div:nth-child(4):not([id]) > div:nth-child(1):not([id]) > div:not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:not([id]) > div:nth-child(1):not([id]) > p:nth-child(2):not([id]) > a:not([id])","body > div#modal-wrap > section#modal-content > div:not([id]) > div:nth-child(2)#cookie-banner > div:not([id]) > div:nth-child(1)#s1 > p:nth-child(5):not([id]) > a:nth-child(4)#button_reject","body > div#cookie-consent-banner > div:nth-child(3):not([id]) > div:nth-child(2):not([id]) > button:nth-child(3)#btn-reject-all","body > div#cc-button > div#cc-text > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","body > div#page > main:nth-child(2)#index > div:nth-child(3)#cookie-settings-modal > div:not([id]) > div#cookie-settings > div:nth-child(4):not([id]) > button:nth-child(3):not([id])","[data-testid=\"consentManager\"]","[data-testid=\"privacyBanner-rejectAll\"]","body > div#_evidon-barrier-wrapper > div:nth-child(2)#_evidon-banner > div:nth-child(1)#_evidon-banner-content > div:nth-child(5):not([id]) > button:nth-child(2)#_evidon-barrier-declinebutton","body > div:not([id]) > div:nth-child(1)#matomoCookieNotification > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button#disallowMatomoCookieNotification","body > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > span:nth-child(1):not([id]) > button:not([id])","body > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > a:nth-child(1):not([id])","body > div:not([id]) > div#cpnb > div#w357_cpnb_outer > div:not([id]) > div:nth-child(2):not([id]) > span:nth-child(2)#cpnb-decline-btn","body > div:not([id]) > div:nth-child(1):not([id]) > div:nth-child(2):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","body > div#a-page > div:nth-child(5)#sc-content-container > div:nth-child(1):not([id]) > div:nth-child(12):not([id]) > div:nth-child(1) > div:nth-child(2)#cookie-consent-window > div:not([id]) > div:nth-child(2) > div:nth-child(1)#cookie-consent-continue > div:not([id]) > a:not([id])","body > div#acris--page-wrap--cookie-permission > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2)#cookie-permission--accept-only-functional-button","body > div#cookieConsentBanner > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(1)#consentMinimal","body > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(3):not([id])","body > div#cookiebar > div:not([id]) > span:nth-child(3)#declineCookie > button:not([id])","body > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(1):not([id]) > button:not([id])","body > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > ul:nth-child(2):not([id]) > li:nth-child(2):not([id]) > button:not([id])","body > div#root > div:not([id]) > div:nth-child(1):not([id]) > div:nth-child(2):not([id]) > div:nth-child(1):not([id]) > button:not([id])","body > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2)#cookieRefuse","body > div:not([id]) > div:not([id]) > div:not([id]) > div#P0-0 > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > ul:nth-child(2):not([id]) > li:nth-child(2):not([id]) > button:not([id])","body > div#cookie > div:nth-child(1):not([id]) > div:nth-child(2):not([id]) > a:nth-child(2):not([id]) > span:not([id]) > span:not([id])","body > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div#main > div:nth-child(11)#cookbar_overlay > div#cookbar > span:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:not([id]) > a:nth-child(3):not([id])","body > div#tc-privacy-wrapper > div#popin_tc_privacy > div:nth-child(2)#popin_tc_privacy_container_button > button:nth-child(1)#popin_tc_privacy_button","body > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > form:nth-child(4):not([id]) > div:nth-child(2):not([id]) > div:nth-child(1):not([id]) > button#cookie_consent_use_only_functional_cookies","body > div#orejime > div:nth-child(1):not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > ul:nth-child(2):not([id]) > li:nth-child(2):not([id]) > button:not([id])","body > app-root:not([id]) > div:not([id]) > app-cookie-banner:nth-child(3):not([id]) > div:nth-child(1):not([id]) > div:nth-child(2)#reject-cookie-link > button#reject-cookie","body > div#tc-privacy-wrapper > div#popin_tc_privacy > div:nth-child(2)#popin_tc_privacy_container_button > button:nth-child(2)#popin_tc_privacy_button_2","body > div#consent > user-consent:nth-child(1):not([id]) > consent-dialog:not([id]) > consent-content:not([id]) > consent-message:nth-child(1):not([id]) > button:nth-child(1):not([id])","body > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > a:nth-child(2):not([id])","body > div#privacy-banner > div:nth-child(3):not([id]) > button:nth-child(1)#privacy-rejected","body > div#cookie > div:not([id]) > div:nth-child(2)#Buttondivanalytic > button:nth-child(2):not([id])","body > div#cookie-law > div:not([id]) > div:nth-child(1):not([id]) > button:nth-child(12):not([id])","body > div#cookie_alert > div:nth-child(2)#cookie_alert_container > div#cookie_alert_text > div:nth-child(2):not([id]) > div:nth-child(2)#js-cookie_alert_button_decline > a#cookie_alert_decline","body > div > div:not([id]) > div:nth-child(1) > div:nth-child(2)#cookieDisclaimer > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(3):not([id]) > button:not([id])","body:not([id]) > dialog:not([id]) > div:nth-child(2):not([id]) > div:not([id]) > div:nth-child(4):not([id]) > div:nth-child(2):not([id]) > button:not([id])","body:not([id]) > section:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","body:not([id]) > div#cc--main > div#cc_div > div:nth-child(1)#cm > div#c-inr > div:nth-child(2)#c-bns > button:nth-child(1)#c-s-bn","body > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > a:nth-child(3):not([id])","body > div#sliding-popup > div#cookiepopup > div:not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","body:not([id]) > div#consent-box > p:not([id]) > span:not([id]) > button:nth-child(2)#decline-cookies","body > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > a:nth-child(3):not([id])","body:not([id]) > section:not([id]).privacy-banner > div:not([id]).privacy-banner__wrap > div:not([id]).privacy-content > div:not([id]).privacy-banner__grid-wrap > div:not([id]).privacy-banner__grid-col.privacy-banner__inner > div:nth-child(3):not([id]).privacy-banner__actions.privacy-banner__set.privacy-banner__btn-wrapper--stacked > button:nth-child(2):not([id]).privacy-banner__btn.privacy-banner__btn--secondary.privacy-banner__reject","body#hgcBody > div#cookies-banner > a:nth-child(6)#btnCookieBannerNo","body > div:not([id]) > div:nth-child(3):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div#__nuxt > div#__layout > div:not([id]) > div:nth-child(1):not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","[data-testid='reject-button']","body > section:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","body:not([id]) > div#__next > div:nth-child(3):not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(4):not([id]) > div:nth-child(2):not([id]) > button:not([id])","body > div#cookie-consent-popup > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2)#cookie-reject","body > div#modal-cookiesettings > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:nth-child(3):not([id]) > div:not([id]) > button:nth-child(3):not([id])","body > div:not([id]) > div:nth-child(1)#react-content > div:nth-child(1):not([id]) > div:not([id]) > div:nth-child(3):not([id]) > div:nth-child(1):not([id]) > button:nth-child(2):not([id]) > span:not([id])","body > div:not([id]) > div:nth-child(1):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","div[data-test-consent-banner-popup] button[aria-label=\"Niet accepteren\"]","body > div#consent-modal > div:not([id]) > div:nth-child(1)#consent-intro > div:nth-child(2):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button#consent-deny-all","body > div:not([id]) > div:nth-child(5):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","body > div#cookielaw_banner > div:nth-child(2):not([id]) > a:nth-child(2)#cookielaw_reject","body > div:not([id]) > div:nth-child(1):not([id]) > div:not([id]) > div:nth-child(3):not([id]) > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","body > div#radix-_r_0_ > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > button:nth-child(3):not([id])","body > div#nimbu-consent > div:not([id]) > div:not([id]) > div:not([id]) > p:nth-child(2):not([id]) > button:nth-child(2):not([id])",".ind-cbar[data-testid=\"ind-cbar\"]",".ind-cbar[data-testid=\"ind-cbar\"] button[save-cookie][data-value=\"0\"]","body > div#wpca-lay-out-wrapper > div:nth-child(1)#wpca-bar > div:nth-child(2)#wpca-bar-meta > button:nth-child(3):not([id])","body > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(1)#cookiebanner-decline[data-testid=\"button-cookie-decline\"]","body > div:not([id]) > div:nth-child(4):not([id]) > div:not([id]) > a:nth-child(4):not([id])","body > div#wrapper > footer:nth-child(3):not([id]) > div#footer > div:not([id]) > div:nth-child(3):not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(4):not([id]) > div:nth-child(1):not([id]) > button:nth-child(2):not([id])","body > div#cc-card > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > a:nth-child(2)#cc-dismiss-btn","body > div#__nuxt > div:not([id]) > div:nth-child(3):not([id]) > section#modal > div:nth-child(2):not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","body > div#cookie-bar > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:not([id])","body > div#CNID_4eb59999-7a35-450d-a08f-1661b81e5bc4 > div:not([id]) > div:nth-child(1):not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2)#refuseAll","body > div#siteWrapper > div:nth-child(1):not([id]) > section:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(1):not([id]) > div:nth-child(4):not([id]) > div:not([id]) > div:not([id]) > div:nth-child(1):not([id]) > div:nth-child(1):not([id]) > button:nth-child(2)#bcSubmitConsentToNone","body > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(3):not([id])","body > div:not([id]) > div:not([id]) > button:nth-child(4):not([id])","body > shn-dialog#firstTimeVisitorCookieDialog > dialog:not([id]) > div:nth-child(2):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > section#cc-window-overlay > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(1):not([id]) > button:nth-child(1):not([id])","body > div#cookie-notice > div:not([id]) > span:nth-child(2)#cn-notice-buttons > button:nth-child(2)#cn-refuse-cookie","body > ticketswap-portal:not([id]) > ul:not([id]) > div:not([id]) > div:not([id]) > span:nth-child(2):not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:nth-child(2)#ez-cookie-notification > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > button:nth-child(2)#ez-cookie-notification__decline","body > div#__nuxt > div:nth-child(2)#__layout > div:not([id]) > div:nth-child(3):not([id]) > div:nth-child(2):not([id]) > div:nth-child(2)#cookie-consent > div:not([id]) > dialog:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > div#cookie-consent-modal-description > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(2):not([id]) > div:not([id]) > button:nth-child(2):not([id]) > span:not([id])","body > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(3):not([id]) > form:not([id]) > button:nth-child(2)#cookie_settings_disallowed","body > main#maincontent > div:nth-child(1):not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(2):not([id])","body > div#svid10_17c33ae315e94c3ae6647bf > div:nth-child(1)#svid12_3f29801717d5618f8df9bf4 > div:nth-child(2):not([id]) > div:not([id]) > button:nth-child(4)#afCookieDecline","body > aza-app:not([id]) > aza-shell:not([id]) > div:nth-child(2):not([id]) > aza-cookie-message:nth-child(1):not([id]) > div:not([id]) > div:not([id]) > div:nth-child(3):not([id]) > button:nth-child(2):not([id]) > span:not([id])","body > div:not([id]) > form:not([id]) > div:nth-child(1):not([id]) > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","body > div#cookie-consent-modal > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:not([id]) > div:nth-child(2):not([id]) > button:nth-child(4):not([id])","body > section#component-cookie-banner > div:nth-child(1):not([id]) > footer:nth-child(4):not([id]) > div:nth-child(1):not([id]) > button:nth-child(2)#cookie-banner-accept-essentials","body > form#cookieConsentForm > div#cookie-consent-modal > div:not([id]) > div#cookie-consent-modal-content > div:nth-child(3):not([id]) > button:nth-child(2):not([id])","body > div#cookie_banner > div:not([id]) > button:nth-child(2):not([id])","body > div:not([id]) > div:nth-child(2):not([id]) > div:nth-child(3):not([id]) > container:nth-child(2):not([id]) > div:not([id]) > div:not([id]) > div#versionized-cookie-banner > div:nth-child(2):not([id]) > ul:not([id]) > li:nth-child(2):not([id]) > button#btn-reject-cookies","body:not([id]) > div#seers-cmp-cookie-data-hol > div:nth-child(2)#SeersCMPBannerMainBar > div:nth-child(2):not([id]) > a:nth-child(2):not([id])","body > div[class][tabindex] > div > div > div:nth-child(2) > div:nth-child(2) > button:nth-child(2)","body > div:not([id]) > div:not([id]) > div#ch2-dialog > div:nth-child(2):not([id]) > button:nth-child(1):not([id])","button[data-qa-selector=\"cookie-consent-configure\"]","label[data-qa-selector=\"input-box\"][data-qa-selector-value=\"MARKETING\"]","label[data-qa-selector=\"input-box\"][data-qa-value=\"true\"]:not(.input-box__disabled) input","consent=0",".cookiefirst-root","#cmpwrapper","script[src*='consent.cookiefirst.com'],.cookiefirst-root,#cmpwrapper",".cookiefirst-root button[data-cookiefirst-action=adjust]","button[data-cookiefirst-action=reject_second]","#cookieBanner [class*='b-cookie-notice-banner__']","#cookieBanner [class*='e-buttons__'] button[class*='m-outline__']","[class*='b-settings__'] [class*='e-button-container__'] button","[class*='b-settings__'] [class*='e-checkbox__']:not([class*='m-unchecked__'])","%22AdConsentGiven%22%3Afalse","div:has(> div > [data-test-id=\"accept-cookies-button\"])","div:has(> [data-test-id=\"accept-cookies-button\"]) a[data-test-id=\"link\"]:not([href])","[data-test-id=\"accept-cookies-button\"]","[data-test-id=\"modal_base\"] form input[name=\"marketing\"]","[data-test-id=\"modal_base\"] form input[type=\"checkbox\"]:checked:not([disabled])","[data-test-id=\"modal_base\"] button[type=\"submit\"]","#popup-cookies","#popup-cookies .cancelar-popup","disclaimerCookies=12=false&14=false&15=false","#cookie-consent[style*=\"max-height\"] #cookie-status-reject","#b1ng-cc","#b1ng-cc .b1ng-cc-no",".fc-cta-do-not-consent,.fc-cta-manage-options,.fc-li-only-placeholder","b1ng_consent=n","[data-react-class=\"CookieNotice\"]",".cc-window[aria-describedby=\"cookieconsent:desc\"]","[data-react-class=\"CookieNotice\"] button",".cc-window[aria-describedby=\"cookieconsent:desc\"] .cc-dismiss",".cookie-notice-layout .cookie-notice-dismiss",".ui-alert.bottom-fixed a[data-href*='cookie-policy']",".ui-alert.bottom-fixed",".ui-alert.bottom-fixed button.close","cmp-cookie-bar","cmp-cookie-bar.initialized","Cookie-Control=","Cookie-Control=notified","body.enable-cookie-control",".cookie-dialog-initial",".cookie-dialog-initial button.g-button.outline","cookie_preferences=%7B%22allow%22%3A%5B%5D","#cookie_modal_placeholder dialog.bm-modal--cookie","Analytics_consent=2","Marketing_consent=2",".MuiDialog-root:has([data-uit=\"accept-all\"], [data-uit=\"store-changes\"])","[role=\"dialog\"] #approveAllCookies[data-uit=\"accept-all\"]","[role=\"dialog\"] [data-uit=\"show-details\"]","[role=\"dialog\"] [data-uit=\"store-changes\"]","[role=\"dialog\"] input[role=\"switch\"]:checked","[role=\"dialog\"] [data-uit=\"accept-all\"], [role=\"dialog\"] [data-uit=\"store-changes\"]",".cookie-alert",".cookie-alert .inner-cookie-alert .consent-actions",".cookie-alert-v2",".cookie-alert-v2 .consent-actions button:nth-of-type(2)",".cookie-alert .consent-actions button.btn-outline-light",".cookie-alert .consent-settings",".cookie-alert .consent-settings input[type=\"checkbox\"]:not([disabled]):checked",".cookie-alert .consent-settings button[type=\"submit\"]","__consent=1",".modCookieBar button[onclick*='declineMatomoConsent']",".modCookieBar","*[aria-labelledby=\"consent-banner-title\"]","#bbccookies-prompt:has(#bbccookies-reject-button)","#consent-banner-title","#bbccookies-reject-button","button[data-testid=\"reject-button\"]","ckns_explicit=1","#cookiePrompt:has(#bbccookies-continue-button)","#bbccookies-continue-button","#bbccookies-prompt","#note .cpref","#note .cpref #cPrefToggle","#cPrefToggle","#cPrefModal label[for=\"tab-4r\"]","#cPrefSave","section.cookie","section.cookie .cookie__container .cookie__close","section.cookie.show .cookie__container","section.cookie.show .cookie__close","#cmp-deny-all",".rcc-f",".rcc-61 > button.rcc-3",".rcc-61",".cookies-document-change-alert",".cookies-document-change-alert button.close","div.fixed.bottom-0.z-50:has(> span > a[href=\"/privacy-policy\"])","div.fixed.bottom-0.z-50:has(> span > a[href=\"/privacy-policy\"]) > button","betway-cookie-policy=true",".cc-window[aria-describedby=\"cookieheading\"]",".cc-window .dp--cookie-check",".cc-window:not(.cc-invisible) .cc-compliance",".cc-window .cc-settings",".cc-window .dp--check-box:checked:not(:disabled)",".cc-window .cc-allow","\"dp--cookie-marketing\":false",".cookies-box",".cookies-box #btn-accept-cookies",".modalwindow-container.bar .modalwindow","#bibliotheek-nl-page",".modalwindow-container.bar .modalwindow button.button.primary.notok","#b_notificationContainer.bnp_ttc","#b_notificationContainer.bnp_ttc #bnp_ttc_close","#bnp_ttc_close","#thp_notf_div:has(a.hpn_top_link[href*=\"linkid=521839\"], a.hpn_top_link[href*=\"bGlua2lkPTUyMTgzOQ\"])",".authorize",".authorize .lnk-disagree","save_open_time=ok","#cookie-content.box-cookie-wrapper","#cookie-content.box-cookie-wrapper #btn-cookie-reject-all","#cookie-content #btn-cookie-reject-all","_bn_mfc=-1",".sygnal24-gdpr-modal-wrap",".sygnal24-gdpr-modal-wrap .sygnal24-gdpr-modal",".sygnal24-gdpr-modal-wrap .sygnal24-gdpr-options input:checked:not([disabled])",".sygnal24-gdpr-modal-wrap .sygnal24-gdpr-accept-choice","gdpr-consent=[\"necessary\"]","#cookies .alert [data-dismiss=alert]","#cookies .alert","cookies=ok","#cookies.c-modal-cookies","#cookies.c-modal-cookies .o-modal__footer","#cookies.c-modal-cookies .o-modal__footer .c-button--secondary","#cookies-settings.c-modal-cookies-settings .o-modal__footer","#cookies-settings .o-list-bare__item:not(.disabled) .o-input-switch input:checked:not(:disabled)","#cookies-settings.c-modal-cookies-settings .o-modal__footer .c-button--secondary","cookies_consent=strictly_necessary","[role=dialog] [data-cy=allowCookiesButton]","[role=dialog] [data-cy=allowCookiesButton] ~ a[href=\"/articles/cookies\"]",".container > h3 ~ button",".container > h3 > input[type=checkbox]:checked:not([disabled])","BokadirektCookiePreferencesMP=Mandatory","#cookiemodal #cookie-donottrack","#cookiemodal:not(.cookiemodal--hidden) #cookie-donottrack","BokioDNT=DoNotTrack","div.cookiePolicy","div.cookiePolicy > span[href='#']","cookiePol=1",".cookiebanner-container",".cookiebanner-container [data-test=adjust-cookies]",".cookiebanner-container .checkbox-container",".cookiebanner-container .checkbox-container input[type=checkbox]:checked:not(:disabled)",".cookiebanner-container .buttons-container button:not([data-test=adjust-cookies])","cookies-accepted=false",".keks-privacy-layer",".keks-privacy-layer #cube-cmp-reject-all",".keks-privacy-layer[open]","acceptedCategories%22%3A%5B%22REQRD%22%5D",".blp-necessary-cookies-banner",".blp-necessary-cookies-banner__button","has-dismissed-necessary-cookies-banner=true","#banner-terms-dismiss","\"haveConsent\":true","#banner-terms","dismissedTermsNotice","#js-cookie-alert #cookie","#js-cookie-alert.show #cookie","#js-cookie-alert #cookie button.closeAlert",".cookieHolder",".cookieHolder .cookie-link","GeneralCookieState=cookiestate",".cookie-consent",".cookie-consent .cookie-consent__customize",".cookie-consent .cookie-consent__details","#consent-analytics:checked","#consent-analytics",".cookie-consent .cookie-consent__save","#cc-banner","#cc-banner #cc-reject","[role=\"dialog\"][aria-modal=\"false\"]:has(a[data-anchor-id=\"cookie-policy\"])","[role=\"dialog\"][aria-modal=\"false\"]:has(a[data-anchor-id=\"cookie-policy\"]) button:last-child","div:has(> h3):has(> p a[data-anchor-id=\"cookie-policy\"]) + div > button:last-child","div:has(> h3):has(> p a[data-anchor-id=\"cookie-policy\"]) ~ div:last-child > button:only-child","CTC=","div.modal.cookiesModal.is-open","div.cookiesModal__buttonWrapper > button[data-closecause=\"close-by-manage-cookies\"]","button#js-manage-data-privacy-save-button","#privacy-banner-lh .lh-close-button","lh-warning-test=manual-no",".cc-cookies .main",".cc-cookies .main .btn-cookies-config button",".cc-cookies .main[style*='display: block'] .btn-cookies-config button","#modalConfigCookies #acceptAdditionalCookies","#modalConfigCookies #acceptAdditionalCookies:checked","#btnConfigCookies button","cookie-agreed=false","#cookie-notification","#cookie-notification .cookie_pref_wrapper .pref-opt.refuse","#cookie_banner #myModal","#cookie_banner #myModal #popupCross","#myModal #popupCross",".incentive-banner","#cookie-compliance","#cookie-compliance [data-cookie-accept]","#js-cookie-banner","#js-cookie-banner .js-cookie-settings-btn","#js-cookie-banner .cookie-banner-content","#js-cookie-banner-modal .cookie-settings","#js-cookie-banner-modal .js-cookie-setting-switch.btn-toggle-on","#js-cookie-banner-modal .js-done-btn","rac=1",".cookie-popup.js-cookie-popup",".js-cookie-popup .js-cookie-popup-close",".js-cookie-popup",".cookie-banner",".cookie-banner .all4-cc-primary-button",".cookie-banner button[aria-label=\"Reject non-essential cookies and continue.\"]","C4_CC=eyJ2ZXJzaW9uIjoxLCJjb25zZW50ZWQiOnRydWUs","#cookie-banner #cookie-see-more","#cookie-banner .cookie-banner.visible #cookie-see-more","#cookie-choices-modal .reject-cookies","#cookie-banner .cookie-banner.visible","dialog[data-cookie-consent]:not([aria-modal]):has(form[data-privacy-consent-form])","dialog[data-cookie-consent] form[data-privacy-consent-form] button[name=\"action\"][value=\"reject\"]","dialog[data-cookie-consent]:has(form[data-privacy-consent-form])","dialog[data-cookie-consent]","#usecookie","#usecookie #usercookie_close","div[role=\"dialog\"][aria-label=\"Cookie settings\"]","xpath///div[@role=\"dialog\"][@aria-label=\"Cookie settings\"]//button[normalize-space()=\"Cookie settings\"]","xpath///div[@role=\"dialog\"][@aria-label=\"Cookie settings\"]//button[normalize-space()=\"Do not accept\"]",".cookiesInfo .closeCookiesInfo",".cookiesInfo",".js-cookie-banner","#js-cookie-banner__button-reject","#js-cookie-banner__button-hide","#csr-cookie-message","#csr-cookie-message #accept_essential_cookies_button","cookies_accepted=essential",".cookie-bar-backdrop","#js-cookie-notification .js-reject-cookie","#js-cookie-notification.opened","#js-cookie-notification.opened .js-reject-cookie","cookie-notification=REJECTED",".cookieNotificationContainer","#cookie-banner #manage-cookies","#cookie-modal #save-preferences","#cookie-modal .toggle:checked","#cookie-modal .reject-all","%22analytics_storage%22%3Afalse","#cookiesjsr #cookiesSize.cookiesjsr-banner","#cookiesjsr","#cookiesSize.cookiesjsr-banner.active","#cookiesSize .cookiesjsr-banner--action .cookiesjsr-btn:not(.important)","#CookieNotification","#CookieNotification .gap-4 > :first-child","#CookieNotification .gap-4","#CookieNotification dialog #marketing-checkbox","#CookieNotification dialog input[type=checkbox]:checked:not(:disabled)","#CookieNotification dialog footer .justify-between > :first-child","__cl_no_analytics=true","__cl_no_marketing=true","#consent-banner","#consent-banner #truste-consent-track","#truste-consent-required","cmapi_cookie_privacy=permit_1_required","#cookie-banner #customizeCookies","#cookie-settings #saveCookies","#analytics-cookies:checked","#analytics-cookies","#marketing-cookies:checked","#marketing-cookies","#cookie-settings",".cookieconsent[data-init=cookieConsent]",".cookieconsent.cookieconsent--active",".cookieconsent [data-cookieconsent=button]","acceptCookies=true",".cookie-prompt-container",".cookie-prompt-container #custom-cookie-banner-container",".cookie-prompt-container #analytic-cookie:checked",".cookie-prompt-container #analytic-cookie",".cookie-prompt-container .confirm-cookies","cookie_policy=false","gsc-cookie-banner","[data-consent-button][data-value=accept_partial]","div.fixed.z-50.rounded-xl:has(> p > a[href*=\"privac\"]):has(> button.button-primary)","#costco-consent-manager [data-testid=\"Popup\"]","#costco-consent-manager [data-testid=\"Popup\"], script[src*=\"/consent-ui/costco-consent-manager\"]","#costco-consent-manager",".cookie-banner-alerts > div:has(button[aria-label=\"Accept\"])",".cookie-banner-alerts button[aria-label=\"Accept\"]","#cookie-config-panel","#cookie-banner #configure-cookies","#cookie-config-panel #reject-cookies","cookiesRejected=1","#CookiesWindow","#CookiesWindow .rodo-window","#cookie-disclaimer","#cookiesel",".box-cookie",".box-cookie .box-cookie__inner",".box-cookie .btn-normal.is-small","disney_cc=ok","#cuvva-app-injection-site button[data-testid=\"accept-cookies\"]","cuvva.app.website.cookie-policy.consent.v2=","#cuvva-app-injection-site button[aria-label=\"Reject all\"]","cuvva.app.website.cookie-policy.consent.v2={%22preferences%22:{%22functional%22:true%2C%22analytics%22:false%2C%22marketing%22:false","[class*=\"PrivacyBar_gdprAgreement\"] [class*=\"PrivacyBar_managePrefsBtn\"]","[class*=\"PrivacyBar_gdprAgreement\"]","[class*=\"CookieManagementModal_confirmBtn\"]","[class*=\"CookieManagementModal_dropdownHeader\"] [class*=\"SwitchButton_toggleSwitch\"] input:checked","%22targeting%22:false","gdpr-consent-popup","[data-rum=\"cookie-consent\"]","[data-rum=\"cookie-consent\"] [data-rum=\"cookie-consent-text\"]","[data-rum=\"cookie-consent\"] [data-rum=\"cookie-consent-text\"] + div > button:first-of-type","[data-rum=\"cookie-consent\"] div.grid input[type=\"checkbox\"]","[data-rum=\"cookie-consent\"] div.grid:has(input[type=\"checkbox\"]:checked:not([disabled]))","[data-rum=\"cookie-consent\"] div.grid ~ div > button:last-of-type","cookie_consent=necessary","#notice-cookie-block .reject-cookies-button","DDM2_cookie_management=%7B%22statistics%22%3A0%2C%22comfort%22%3A0","div[role=\"dialog\"][class*=\"CustomCookieBanner\"]","#onetrust-consent-sdk .ot-pc-refuse-all-handler","#cookies-modal","dialog.js-cookie-bar","dialog.js-cookie-bar .js-reject-all","CookieLevel=Functional",".MuiDialog-root [role=dialog] button[aria-label^=\"Odrzuć wszystkie i zamknij popup\"]",".custom-cookiebar",".custom-cookiebar .custom-cookiebar__link",".cc-window.cc-visible",".cc-window .cc-dialog",".cc-window.cc-visible .cc-consent-require-only","dji_consentmanager",".privacy_policy_sec",".privacy_policy_sec .cookieinfocustom","#cookiemodal .refuse_all_cookie","#cookiemodal .acceptchoices","_cookie_ads=0",".c-notice + .cursor-pointer","EU_COOKIES_CONSENT=true","#cookiebanner.cookieAcceptBar","#cookiebanner.cookieAcceptBar #cookiebot-container","#cookiebot-container div.manage-preferences","#cookiePreferencesModal-card","#cookiePreferencesModal-card input[type=checkbox][data-type]:checked","#cookiePreferencesModal-card #cookieModalButton","marketing%3Afalse","div[class*=\"cookie-banner-\"]","div[class*=\"cookie-banner-\"] [class*=\"cookie-footer-\"]","div[class*=\"cookie-banner-\"] [class*=\"cookie-footer-\"] > button:not([data-testid=\"cookie_banner_notice\"])","#ari-nw-x","#ari-nw-x .ari-nw-btn","#ari-nw-x button.ari-opx-btn[data-key='consent:set']","#ss-su #ss-ck-a0","#ss-su #ss-ck-f0","#ss-su #ss-ck-s0","#ss-su #ss-rl-f1-btn","#ss-ck-f0.ari-h1","#ss-ck-s0.ari-h1","#ss-ck-a0.ari-h1","cookie-wall.popup-cookies","cookie-wall.popup-cookies .cookie-next_btn","cookie-wall.popup-cookies .cookie-step_two","cookie-wall.popup-cookies .cookie-step_two input.cookie-consent:checked:not(:disabled)","cookie-wall.popup-cookies .cookie-step_two .save_btn","%22ad_storage%22%3A%22denied%22",".js-overlay .js-consent .js-consent-selected",".js-consent .js-consent-option.is-selected[data-value=stat]",".js-consent .js-consent-selected","cks=req","stat",".cc-type-info[aria-describedby=\"cookieconsent:desc\"] .cc-dismiss","#cookiePopup [data-trigger=launchCookieDetails]","#cookiesModal [data-trigger=saveCookiePrefs]","cookiePrefs=","#cookiePopup","#cookiesModal","#cookiesModal #functionalCookies:checked","#cookiesModal #functionalCookies","#cookiesModal #advertisingCookies:checked","#cookiesModal #advertisingCookies","#gdpr-banner","#gdpr-banner-decline",".cookie-wrapper",".cookie-wrapper > .cookie-notice","[data-test-id=cookie-notice-reject]","#cookieBanner button[data-fragment=button]","#cookieBanner button[data-fragment=button]:last-of-type","[role=dialog][data-smtype=Dialog_alert] button[data-fragment=button]","[role=dialog][data-smtype=Dialog_alert] [data-fragment=switch] input:not([disabled])[value=true]","[role=dialog][data-smtype=Dialog_alert] button[data-fragment=button]:last-of-type","cookies_analytics=false","#edp-cookies-banner","#edp-cookies-banner .edp-cookies-refuse","edp_cookie_agree=0","app-aviso-cookies .c-aviso-cookies","app-aviso-cookies .c-aviso-cookies__btn","#educacentrosPrivacyPolicyLayer","#cookie-message #close-cookie-message","#cookie-message","#__next button.button-yes + button.button-no","#huk_cookie_prefernce_panel","#huk_cookie_prefernce_panel #EU_OPIN_REJECT","EKD_OPTIN=1",".cookie-bar__wrapper:has(.cookie-bar__message--top)",".cookie-bar__wrapper .cookie-bar__message--top",".cookie-bar__wrapper .cookie-bar__container","[data-testid=\"cookie-banner\"]","[data-testid=\"accept-all-cookies-button\"] ~ [data-testid=\"cookie-settings-button\"]","[data-testid=\"reject-all-cookies-button\"]","[data-testid=\"cookie-settings-button\"]","[data-testid=\"accept-all-cookies-button\"]",".modal:has(> .modal-content > .cookie-consent)",".cookie-consent #cookieDisagree","#consent-cookie-modal","#consent-cookie-modal #cookie-selection-button","#consent-cookie-modal input[type=checkbox]:checked:not(:disabled)","EMR-CookieConsent-Advertising=0","#block-eh-default-cookiebannerfixedblock","#block-eh-default-cookiebannerfixedblock .js-cookie-alert","#block-eh-default-cookiebannerfixedblock .js-cookie-alert .alert-close","#gdprBanner","#gdprBanner .js-close-btn","#app > div:has(a[href*=\"business.safety.google\"])","#app > div:has(a[href*=\"business.safety.google\"]) p + div > button","#app > div:has(a[href*=\"business.safety.google\"]) p + div > button:last-child","[role=dialog] form input#MARKETING","[role=dialog] form input[type=checkbox]:checked","[role=dialog] form button[type=submit]","cconsent=1000",".cookie-banner-container",".cookie-banner-container button.preferences","#ccc-optional-categories .checkbox-toggle-input:checked","\"analytics\":\"revoked\"",".global-cookie.js-cookie-banner",".global-cookie.js-cookie-banner .global-cookie__button",".global-cookie.js-cookie-banner:not(.global-cookie__hidden)","_consent_banner_read=true","#clb.clb-container","#clb.clb-container #moreSettings","#clb #moreSettings","#clb #clb-panel-2","#clb #switch2[data-active=true]","#clb #saveSettings","dws01-level=1","#es-cookie-banner","#es-cookie-banner #es-consent-settings-btn","#es-consent-settings-btn","#onetrust-consent-sdk input.category-switch-handler:checked","#rgpd","#rgpd #rgpd_refus","#rgpd_refus","_ecdg=assistance_O#audience_N#targeting_N","xpath///div[h2[normalize-space()=\"Ustawienia prywatności i cookies\"]][.//button[normalize-space()=\"Zgadzam się\"]]","xpath///div[h2[normalize-space()=\"Ustawienia prywatności i cookies\"]]//button[normalize-space()=\"Zmień ustawienia\"]","xpath///div[h2[normalize-space()=\"Ustawienia prywatności i cookies\"]]//button[normalize-space()=\"Zezwól na wybrane\"]",".cookies-line",".cookies-line a[href=\"/cookies-policy\"]",".cookies-line.show","[data-cookie-hint]","[data-cookie-hint] [data-cookie-hint-save-settings]","[data-cookie-hint] [data-cookie-first]","[data-cookie-hint] [data-cookie-hint-settings]","[data-cookie-settings] #cookie-setting-1","cookieHint=1","cookieAllowed=1","div#klaro","xpath///div[contains(@class,'pointer-events-none')]//button[normalize-space()='Accept all' or normalize-space()='Tout accepter']","xpath///button[normalize-space()='Customize' or normalize-space()='Personnaliser']","xpath///button[normalize-space()='Decline' or normalize-space()='Refuser']","escaparium_cookie_consent_decided=1","[data-cy=\"cookies-dialog\"]","[data-cy=\"cookies-dialog\"] [data-cy=\"personalize-cookies-button\"]","#personalize-menu [data-cy=\"accept-essentials-button\"]",".cdk-overlay-container",".cdk-overlay-container app-esaa-cookie-component",".btn-cookie-refuser","#cookie-consent-banner .wt-cck--container",".wt-cck--actions-button[href=\"#refuse\"]","%22cm%22%3Atrue%2C%22all1st%22%3Afalse","#tf-modal-container:has(.cookie-modal__footer)","#tf-modal-container .cookie-modal__footer .js-nl-modal-decline","#tf-modal-container .cookie-modal__footer","efrg_v1_tracking_full=0","common-tracking-optin","common-tracking-optin p.opt-in__text-item:nth-of-type(2) > a:last-of-type",".privacy-bar",".privacy-bar #close-rgpd-notice","#close-rgpd-notice","#cookieBanner.extra-cookie-banner",".c_extra-cookie-preference-popup","#cookieBanner #js-cookie-preferences",".c_extra-cookie-preference-popup #saveCookiePreference",".c_extra-cookie-preference-popup .js-cookie-checkbox:checked","[role=\"dialog\"]:has(a[href*=\"/policies/cookies/\"]) div[aria-hidden=\"true\"] + div[role=\"button\"][tabindex=\"0\"]","[role=\"dialog\"]:has(a[href*=\"/policies/cookies/\"])","[data-testid=\"cookie-policy-manage-dialog-decline-button\"]","#cookie-bar #cookieBarClose","#cookie-bar[aria-hidden=\"false\"]","#cookie-bar #cookieBarClose .cookie-bar-close","FSE-COOKIEBAR=hide","#gdpr_cookie_info_bar-wr .gdpr-close-button","#gdpr_cookie_info_bar-wr:not(.d-none) .gdpr-close-button","div:has(> div > div > button[name=\"gdpr_agree_btn\"])","button[name=\"gdpr_agree_btn\"]","a[href='/?cookie=1'] > img[title*='cookies']","a[href='/?cookie=1']",".c-cookie-notice.js-cookie-bar",".c-cookie-notice.js-cookie-bar .c-cookie-notice__button",".c-cookie-notice.js-cookie-bar.show .c-cookie-notice__button",".fancybox-wrap:has(#cookiemanager-popup)","#cookiemanager-popup #cookie-modal-close","cookieConsent={\"cookie\":\"rejected\",\"cookieThird\":\"rejected\"}",".dx-cookie-banner:has(.dx-cookie-banner-close)",".dx-cookie-banner .dx-cookie-banner-close","CookiePolicy=OK","#gdpr_notification_container #gdpr_reject_button",".popup-container:has(.cookie-links #js-cookie-reject)",".cookie-links #js-cookie-reject","\"marketing\":false","#cookie #cookies-marketing","#cookie .accept-all","#cookie a.settings","#cookie .cookie-settings button.close","allow_necessary=true",".cookieCheckContainer",".cookieCheckContainer .closeBtn","ACP=1","[role='dialog'] input[name='cookieConsent']","[role='dialog'] button[type='submit']","[role='dialog'] button[role='checkbox'][data-state='checked']:not([data-disabled])","#cookie-mask","#cookie-mask #cookieContainer","#cookieContainer #btn-cookie-accept-edit","#cookier-page-2 #btn-cookie-accept-nothing","cookie_accepted={\"nothing\": 1}","gf-notifications .notification:has(a[href^=\"https://policies.google.com/technologies/cookies\"])","gf-notifications .notification a[href^=\"https://policies.google.com/technologies/cookies\"]","gf-notifications .notification:has(a[href^=\"https://policies.google.com/technologies/cookies\"]) button.notification__close",".message--cookie",".message--cookie .message__close",".message--cookie:not(.message--closed)","accepted_cookies=true",".fk-cookie-warning",".fk-cookie-warning .cookie-warning-content",".fk-cookie-warning .cookie-warning-content button:nth-of-type(2)","fk_hide_cookie_warning=true",".cmp__consent .cmp__preferences-button",".cmp__consent",".cmp__service-groups__buttons button:not(.button--primary)","C0002:0,C0003:0,C0004:0","#nee_fpl_cookie_policy_banner","#fpl_cookie_policy_banner_close","#cookie-banner .btn-close-cookie",".cookies-block",".cookies-block button","fuqer-allow-cookies=1",".cm-custom-cookie-line",".cm-custom-cookie-line a[onclick*='fn_show_cookie_popup']","#cookie_popup form[name=cookie_settings]","#cookie_popup input.consent-checkbox:checked:not([disabled])","#cookie_popup input[type=submit][name*='save_settings']","consent_cookie=%7B%22ad_storage%22%3A%22denied%22","#privacy_modal",".gfu-floating-notification-box--fixed:has([data-qa^=\"cookie-policy-box\"])","[data-qa^=\"cookie-policy-box\"] [data-qa=\"cookie-policy-button:AcceptAll\"]","[data-qa^=\"cookie-policy-box\"]","#modalCookies","#modalCookies #ck_marketing","#modalCookies a[data-action=\"preferencias\"]","#modalCookies .preferencias","#modalCookies .preferencias input[type=checkbox]:checked:not([disabled])","#modalCookies a[data-action=\"aceptar\"]","gc-cookie=%7B%22estadisticas%22%3A0%2C%22marketing%22%3A0%7D",".modal-cookie",".cookie-consent-popup .cookie-consent-popup__decline-button","cookie_consent_acquired=false",".push-banner-consent",".push-banner-consent button.close","[class*=\"CookieConsentBanner_banner\"]","[class*=\"CookieConsentBanner_customizeButton\"]","[class*=\"CookiePreferencesModal_rejectButton\"]","gk-cookie-consent=%7B%22necessary%22%3Atrue%2C%22analytics%22%3Afalse%2C%22marketing%22%3Afalse%2C%22functional%22%3Afalse%7D","#editconsent","#gu-cookie-control","#gu_analytics_switch_off","#gu_ads_switch_off","#gu-consent-confirm","gu_consent_set=true","gu_analytics=false","gu_remarketing=false",".cookies-modal",".show-cookies-modal .cookies-modal #cookies-accept",".show-cookies-modal .cookies-modal #cookies-reject",".cookie-label",".cookie-label .js-cookies-hide",".cookie-label .close-btn","saved_agree=1","#banner-cookie","#banner-cookie #banner-cookie-button","body.with-banner-cookie #banner-cookie","#banner-cookie-button .btn","#cookieBanner a[href*='cookies_agreed=']","#cookieBanner span[onclick*='cookieBanner']",".cookie-consent-modal.active",".cookie-consent-modal #checkbox_analiticas",".cookie-consent-modal button.config",".cookie-consent-modal #checkbox_analiticas:checked",".cookie-consent-modal .btn.accept","cookies_allowed=true","#cookies-info","#cookies-info > .main-container > button","#cookies-info.active","#privacy-banner","#privacy-banner #privacy-banner-close","gs_privacy_accepted=true","dialog#consent-modal button.btn-invisible","dialog#consent-modal","#perfModal","#perfModal #refuseCookies","#perfModal #refuseCookies:not(.perfModal__btn__frozen)","OptanonAlertBoxClosed=","[data-target='consent-wrapper']","[data-target='consent-wrapper'] [data-action='cookies-aanpassen']","[data-target='consent-wrapper'] .consent:not(.hidden)","[data-target='cookies-aanpassen'] [data-action='save-cookies']","[data-target='cookies-aanpassen'] input[type=checkbox]:checked:not(:disabled)","cookies_consent=1","#cookie_consent_model","#analyticsCookieToggle:checked, #prefernceCookieToggle:checked, #marketingCookieToggle:checked","#customize_cookies","%22analytics%22%3Afalse%2C%22preference%22%3Afalse%2C%22marketing%22%3Afalse","div.fixed.inset-0.drop-shadow-2xl","div.fixed.inset-0.drop-shadow-2xl button[aria-haspopup=\"dialog\"]","div[role=\"dialog\"] button[type=\"submit\"]","cookieConsent=true",".cookie-banner .closeme",".notices--bottom_fixer .js-notice[data-notice-id=\"1\"]",".notices--bottom_fixer .js-notice[data-notice-id=\"1\"] .js-noticeDismiss","div[role=\"dialog\"][aria-label^=\"Privacy Disclosure\"]",".cookie-policy[role=dialog]",".cookie-policy[role=dialog][aria-labelledby=cookie-policy-heading]",".cookie-policy[role=dialog] button.clear",".cookie-policy[role=dialog] [data-ref=marketing]",".cookie-policy[role=dialog] .cookie-checkmark.checkable.checked",".cookie-policy[role=dialog] button.orange","\"cookie_consent_beste_ervaring\":false",".popup-background[data-popup='consent']",".popup-background[data-popup='consent'] .popup-manage-consent .save-settings",".popup-background[data-popup='consent']:not(.hidden) .popup-consent",".popup-background[data-popup='consent'] .popup-consent .manage-cookies",".popup-background[data-popup='consent'] .popup-manage-consent input[type=checkbox]:checked:not(:disabled)","hemsol-consent-marketing=false","section.gdpr-wrapper .gdpr-button-accept","section.gdpr-wrapper .gdpr-button-reject","section.gdpr-wrapper","paper-dialog.cookie-dialog","section.cookie a[href*='t=cookiest&cookiev=4']",".notification-banner:has(a[href*=\"/cookie-policy/\"])",".notification-banner a[href*=\"/cookie-policy/\"]",".notification-banner:has(a[href*=\"/cookie-policy/\"]) button.close-notification-banner",".huawei-bootom-cookie",".huawei-bootom-cookie .huawei-cookie-close","app-cookie-message .cookie-message-box","app-cookie-message .cookie-message-box__close-button button","#consent-container #consent","#consent button[data-bs-target='#cookieSettings']","#cookieSettings .modal-footer","#grantAdStorageCookies:checked","#cookieSettings button[onclick*='saveCookieSettings(false)']","#consent-container #consent,#cookieSettings","#header-gdpr","#header-gdpr #header-gdpr-in-btn button","#header-gdpr.is-active","gdprCookieData=ok","#cookie.view:has(.agree .btn)","#cookie .agree .btn","#cookie.view","#modal-cookies","#modal-cookies-options","#modal-cookies .cookies-settings-link","#cookieMarketingSwitch:checked","#cookieMarketingSwitch","#modal-cookies-options a[href*='confermaImpostazioni']","#capa_galleta","#capa_galleta #acepto_galleta","#cookie-banner [data-action=decline-cookies]","site_cookie_consent_declined=1","#notifica-cookies","#notifica-cookies .btn-chiudi","[data-testid=consent-banner]","[data-testid=consent-banner] [data-testid=reject-button]","COOKIE_PREF=ANL_0|PSN_0|PRTN_0","xpath///div[contains(., \"Vill du tillåta användningen av cookies från Instagram i den här webbläsaren?\") or contains(., \"Allow the use of cookies from Instagram on this browser?\") or contains(., \"Povolit v prohlížeči použití souborů cookie z Instagramu?\") or contains(., \"Dopustiti upotrebu kolačića s Instagrama na ovom pregledniku?\") or contains(., \"Разрешить использование файлов cookie от Instagram в этом браузере?\") or contains(., \"Vuoi consentire l'uso dei cookie di Instagram su questo browser?\") or contains(., \"Povoliť používanie cookies zo služby Instagram v tomto prehliadači?\") or contains(., \"Die Verwendung von Cookies durch Instagram in diesem Browser erlauben?\") or contains(., \"Sallitaanko Instagramin evästeiden käyttö tällä selaimella?\") or contains(., \"Engedélyezed az Instagram cookie-jainak használatát ebben a böngészőben?\") or contains(., \"Het gebruik van cookies van Instagram toestaan in deze browser?\") or contains(., \"Bu tarayıcıda Instagram'dan çerez kullanımına izin verilsin mi?\") or contains(., \"Permitir o uso de cookies do Instagram neste navegador?\") or contains(., \"Permiţi folosirea modulelor cookie de la Instagram în acest browser?\") or contains(., \"Autoriser l’utilisation des cookies d’Instagram sur ce navigateur ?\") or contains(., \"¿Permitir el uso de cookies de Instagram en este navegador?\") or contains(., \"Zezwolić na użycie plików cookie z Instagramu w tej przeglądarce?\") or contains(., \"Να επιτρέπεται η χρήση cookies από τo Instagram σε αυτό το πρόγραμμα περιήγησης;\") or contains(., \"Разрешавате ли използването на бисквитки от Instagram на този браузър?\") or contains(., \"Vil du tillade brugen af cookies fra Instagram i denne browser?\") or contains(., \"Vil du tillate bruk av informasjonskapsler fra Instagram i denne nettleseren?\")]","xpath///button[contains(., 'Отклонить необязательные файлы cookie') or contains(., 'Decline optional cookies') or contains(., 'Refuser les cookies optionnels') or contains(., 'Hylkää valinnaiset evästeet') or contains(., 'Afvis valgfrie cookies') or contains(., 'Odmietnuť nepovinné cookies') or contains(., 'Απόρριψη προαιρετικών cookies') or contains(., 'Neka valfria cookies') or contains(., 'Optionale Cookies ablehnen') or contains(., 'Rifiuta cookie facoltativi') or contains(., 'Odbij neobavezne kolačiće') or contains(., 'Avvis valgfrie informasjonskapsler') or contains(., 'İsteğe bağlı çerezleri reddet') or contains(., 'Recusar cookies opcionais') or contains(., 'Optionele cookies afwijzen') or contains(., 'Rechazar cookies opcionales') or contains(., 'Odrzuć opcjonalne pliki cookie') or contains(., 'Отхвърляне на бисквитките по избор') or contains(., 'Odmítnout volitelné soubory cookie') or contains(., 'Refuză modulele cookie opţionale') or contains(., 'A nem kötelező cookie-k elutasítása')]","[role=\"dialog\"][aria-modal=\"true\"]:has(a[href*=\"/1896641480634370\"]) div[aria-hidden=\"true\"] + div[role=\"button\"][tabindex=\"0\"]","[role=\"dialog\"][aria-modal=\"true\"]:has(a[href*=\"/1896641480634370\"]) input[role=\"switch\"]","[role=\"dialog\"][aria-modal=\"true\"]:has(a[href*=\"/1896641480634370\"]) input[role=\"switch\"][aria-checked=\"true\"]","[role=\"dialog\"][aria-modal=\"true\"]:has(a[href*=\"/1896641480634370\"]) div[role=\"button\"][tabindex=\"0\"]:not([aria-haspopup]):not([aria-hidden=\"true\"] *)","[role=\"dialog\"][aria-modal=\"true\"]:has(a[href*=\"/1896641480634370\"])",".js-cookie-message",".js-cookie-message #cookie-chiudi","ISP_Cookie=1.1","IntesaSanpaoloTracciatura=1","#cookiebox","#cookiebox a.close","#layout div:has(> div > div > span > button[title='EXT_COOKIE_POLICY'])","#layout div:has(> span > button[title='EXT_COOKIE_POLICY']) + div button","pkobp-cookie-policy=true",".overlayContent a[onclick^=\"optin\"]",".overlayBG",".header-slideout-overlay-cookie",".pop-cookie","#rti-privacy-open-modal-btn-id","#rti-privacy-close-btn-id","#iworks_cookie_notice","iWorks_Footer_Notice_close=hide","body.loaded","#iworks-footer-notice-button-close","#cp-wrapper","#cp-wrapper #cp-small","#cp-small button[onclick*='cp-large']","#cp-large","#cp-large input[type=checkbox]:checked:not([disabled])","#cp-large form > input[type=button]:not([onclick*='setConsentAll'])","#cookies.cookies-box","#cookies.cookies-box button[onclick*=jnecookies]",".MuiDialog-root:has([role=dialog] form a[href*='/compliance'])",".MuiDialog-root [role=dialog] form a[href*='/compliance']",".MuiDialog-root [role=dialog] form:has(a[href*='/compliance']) button[type=button]",".MuiDialog-root [role=dialog] form input[id^='cookie-consent-']",".MuiDialog-root [role=dialog] form input[id^='cookie-consent-']:checked",".MuiDialog-root [role=dialog] form:has(input[id^='cookie-consent-']) button[type=submit]","[data-testid=modal_cookie-consent]","[data-testid=modal_cookie-consent] .modal-bottom button.jt-btn-outline","[data-testid=modal_cookie-consent] #marketingConsent","[data-testid=modal_cookie-consent] input[type=checkbox]:checked:not([disabled])","[data-testid=modal_cookie-consent-accept]","jt-cookie-consent-extended=%7B%22ad_storage%22%3Afalse%2C%22analytics_storage%22%3Afalse","div.fixed:has(#marketingCookies)","#marketingCookies","#statisticCookies[aria-checked=\"true\"], #marketingCookies[aria-checked=\"true\"]","xpath///div[.//button[@id='marketingCookies']]//button[normalize-space()='Auswahl bestätigen']","cookieChoiceDone=true","acceptMarketing=false","acceptStatistic=false","#cookiebanner-popup","#jg-chrome-header","#cookiebanner-popup #accept-essential-Cookies","necessary:true%2Cpreferences:false",".consent-banner",".consent-banner .consent-banner__actions button.basic-button",".consent-banner__actions button.basic-button.secondary",".consent-modal__footer button.basic-button.secondary",".consent-modal .base-modal__body a","label.consent-switch input[type=checkbox]:checked",".consent-modal__footer button.basic-button.primary",".s_box_avvisocookie",".s_box_avvisocookie a[onclick*=juzaphoto_refuse_all_cookies]","juzaphoto_refuse_all_cookies=ok","#cookie-pop-bn","xpath///div[@data-nosnippet][contains(., 'uses cookies from Google')]","xpath///div[@data-nosnippet][contains(., 'uses cookies from Google')]/following-sibling::div/div[contains(., 'Got it')]","ACCEPTED_COOKIES=true","#lawcookie","#lawcookie .lc-close","#lawcookie.lc-show",".content-container.gdpr-banner, .content-container.non-gdpr-banner",".gdpr-banner .customize-button",".non-gdpr-banner .privacy-text-content button","[role=dialog] .confirm-choices","[role=dialog] input.toggle-switch[aria-labelledby=performance]:checked","[role=dialog] input.toggle-switch[aria-labelledby=research]:checked","[role=dialog] input.toggle-switch[aria-labelledby=remarketing]:checked","#root > .chakra-stack:has(> div > p > a[href=\"/cookies\"])","button[aria-label^=\"Tilpass informasjonskap\"]","xpath///button[contains(., \"Lagre val\")]",".kvib-switch__root[data-state=\"checked\"]","#cookie_monster [onclick*='CookieMonster.denyAll']","#cookie_monster.is-show [onclick*='CookieMonster.denyAll']","#cookie_monster.is-show","#b14cookieconsent","#b14cookieconsent-dialog","#b14cookieconsent .b14cookieconsent__checkbox:checked:not([disabled])","#b14cookieconsent .b14cookieconsent__button[data-action=selected]","b14cookieconsent=necessary%2C1","#react-consent-modal","#react-consent-modal .flex.flex-column","#react-consent-modal .flex.flex-row.justify-between button:first-child",".cookie:has(.cookie__inner .cookie__button)",".cookie > .cookie__inner > .cookie__button > a","#loader.is--show",".cookie","cookiesubmit=1","#cookie_consent #cookies_accept","#cookie_consent [role=dialog]","#cookie_consent [data-test=ModalCloseButton]","__kwc_agreed=false","#ccpa-request-consent","#ccpa-request-consent .settings button","#ccpa-request-consent.ccpa-banner--visible .settings button",".ReactModal__Content:has(.toggle-grid) .modal__footer button.button--vibrant--filled",".ReactModal__Content:has(.toggle-grid)","#ccpa-request-consent button.close","#cookie-notice #close-notice","notice=true","kb-cookie-consent-dialog","sb1-optin-v3=","#cookie-notice-full-consent","#cookie-notice-full-consent .cn-accept-all-cookies","#__next div:has(> div > div > div > p > a[href=\"/polisa-o-postovanju-privatnosti\"]):has(button[aria-label=\"Prihvatam\"]), #__next section[class*=\"_consentHolder\"]",".cookieconsent .cc_banner-wrapper",".cookieconsent .cc_banner-wrapper [onclick*='refuseAllCookiesPreferences']",".cookieconsent .cc_banner",".cc_banner [onclick*='refuseAllCookiesPreferences']","_cprefs=%7B%22stats%22%3A1%2C%22fct%22%3A1%2C%22mkt%22%3A1%7D","#qc-cmp2-ui, #qc-cmp2-usp","#qc-cmp2-usp .qc-usp-ui-content button[mode=\"primary\"]","#qc-cmp2-mspa-success-modal-button-footer-container button","#qc-cmp2-container button.qc-cmp2-link-inline","#reject-all-btn","#save-and-exit","#js-cookie-section","#js-cookie-section #js-cookie-consent-deny","#js-cookie-section.show","cookieConsent=false","[data-controller=cookie-bar]","[data-controller=cookie-bar].show","[data-controller=cookie-bar] [data-action='click->cookie-bar#customize']","[data-controller=cookie-bar] [data-cookie-bar-target=consentOptions]","[data-cookie-bar-target=analytics]:checked,[data-cookie-bar-target=preferences]:checked,[data-cookie-bar-target=marketing]:checked","[data-controller=cookie-bar] [data-action='click->cookie-bar#acceptSelection']","#bannerCookies #cookieBanner","#cookieModal #rejectCustomizationsBtn","ad_storage=denied","#gdpr","#gdpr #gdpr-button","#showcookie","#showcookie #acceptCookie","div:has(> div > a[href*='/privacy-policy'])","[data-testid=\"CookieModal\"], .klaro > .cookie-modal","[data-testid=\"CookieModal-ConsentRefuse-Button\"]","LeetchiRGPDCookie=%7B%22security%22%3Atrue%2C%22analytics%22%3Afalse%2C%22marketing%22%3Afalse",".cookie-preferences-banner",".cookie-preferences-banner .reject-all-cookies",".cookie-preferences-banner .dismiss-banner","analytics%22%3Afalse","[class*=\"ConsentModal_consent-modal__modal-overlay\"]","[data-test=\"cookie-necessary-button\"]","[data-test=\"age-gate-overlay\"]","AGE_GATE=","%22key%22%3A%22analytics%22%2C%22value%22%3Afalse","section[aria-label=\"Cookie banner\"]","section[aria-label=\"Cookie banner\"] button[aria-haspopup=\"dialog\"]","[role=\"dialog\"] button[class*=\"_secondary_\"]",".consent-banner .cookie-decline","tracking_consentv2=declined","#cookieNotice > a.btncookieNoticesettings","section.consent-banner","section.consent-banner button.hide-consent","#cookiebar.mod_cookiebar",".cookieBar-filler","#cookiebar[data-component='bw.bnl.tracking']","#cookiebar.noticeActive .modalwindow-container.bar","#cookiebar button.notok","trackingapprovedv3=false","#cookie-consent-popup","#cookie-consent-popup #cookie-consent-accept-selected","#cookie-consent-popup input[type=checkbox]:checked:not(:disabled)","analytics_cookies=false!personalizationAndMarketing_cookies=false",".consent-categories-modal-wrapper","#consent-categories-modal [data-modal-consent-open-settings]","#edit-consent-app input[name=consent-category][value=nc]:checked","#edit-consent-app input[name=consent-category]:checked:not(:disabled)","#consent-categories-settings [data-modal-submit]","#consent-categories-modal","#cookie-notice:has(.cookie-btn[onclick])","#cookie-notice .cookie-btn[onclick]","#cookie-notice[style*='visibility: visible'] .cookie-btn[onclick]","accepts=Y","#consent_modal .over-18__manage-cookies-link, #legalAgreementModal [data-test-id='manage-cookies']","#consent_modal .over-18__manage-cookies-link, #legalAgreementModal.open [data-test-id='manage-cookies']","#consent_modal .over-18__manage-cookies-link","[data-testid='PrivacyPreferenceCenterWithConsentCookieContent']","[data-testid='PrivacyPreferenceCenterWithConsentCookieContent'] input[data-testid='PrivacyPreferenceCenterWithConsentCookieSwitch']:checked","xpath/(//*[@data-testid='PrivacyPreferenceCenterWithConsentCookieContent']//button[@data-testid='ButtonStyledButton'])[last()]","#legalAgreementModal [data-test-id='manage-cookies']","#ManageCookies [data-test-id='confirm-my-choices']","#ManageCookies input[type='checkbox']:checked:not([disabled])","[data-testid='PrivacyPreferenceCenterWithConsentCookieContent'], #legalAgreementModal.open, #ManageCookies [data-test-id='confirm-my-choices']","[data-testid=cookies-container]","[data-testid=cookie-bar] [data-testid=cookie-button-personalize]","[data-testid=cookie-modal-container] [data-testid=option-cards]","[data-testid=option-cards] [data-testid=div_Switch]:has(input[data-testid^=option-card-switch]:checked)","[data-testid=Modal_ModalContent]:has([data-testid=cookie-modal-container]) [data-testid=div_Modal_Footer] button","livelo_share_cookies={\"essentials\":true,\"performance\":false,\"publicity\":false}","#cookie-banner #cookie-consent-settings","#cookie-banner #cookie-consent-view","#cookie-banner #cookie-settings-view","#cookie-form input[type=checkbox]:checked:not(:disabled)","#cookie-banner #cookie-settings-save","analytic%3A0","#cookieChoice","#cookieChoice a[href='#modalCookieChoice']","#modalCookieChoice","#modalCookieChoice input[type=checkbox]:checked","#modalCookieChoice button[onclick*=cookie_statistici]","loeschertechcookieadv=1",".cookie-overlay","#cookiePopup .reject-cookie","_site_acceptance=0","div:has(> #notice-cookie-block)","[data-dialog-ref-name=\"cookie-text-popup\"]","#notice-cookie-block #btn-manage-cookie","#btn-manage-cookie-save-preferences","#cookie-text-popup input[type=\"checkbox\"]:checked","%22marketing%22%3Afalse%2C%22analytic%22%3Afalse","app-cookie-modal .top-info-cookie","app-cookie-modal .top-info-cookie .close-x","PatientPortalCookieMonit=1",".cookies-notice-container",".cookies-notice-container .cookies-notice-button","cookies_notice_accepted=1",".js-gdpr-banner-top-hide",".js-gdpr-banner .js-gdpr-banner-top-hide",".js-gdpr-banner-top-hide .js-gdpr-banner-disagree","cookie_banner=false",".popuppanel4 a[href*=\"/info/cookie/\"]",".popuppanel4 .js-popupclose",".popuppanel4",".c-cookie-modal",".c-cookie-modal #cookieModal",".c-cookie-modal__buttons--container button[aria-label=\"Settings\"]",".c-cookie-modal__options",".c-cookie-modal__options input[role=\"switch\"]:checked:not([disabled])",".c-cookie-modal__buttons--container button[aria-label=\"Save Cookie Settings\"]",".makita-footer-warning",".makita-footer-warning .js-makita-modal[data-src*='privacysettings']",".about-cookies a[data-post*='allowcookie=false']",".cookies-notification-wrapper .cookie-accept-all-cta",".cookies-notification-wrapper .customise-cookies-cta button",".cookies-notification-wrapper .cookie-details-section",".cookies-notification-wrapper .cookie-details-section input[type=checkbox]:checked:not(:disabled)",".cookies-notification-wrapper .cookies-notification-bottom div:not(.hideCookiesPreferenceBtn) > button","#cookies-banner","#cookies-banner [class*=\"CookiesFooter-module\"]","#cookies-banner [class*=\"CookiesFooter-module\"] > button:nth-child(2):not([id])","#cookies-banner [class*=\"CookiesFooter-module\"] > button:first-child:not([id])","#cookies-banner [class*=\"CookiesSettings-module\"][class*=\"buttonsWrapper\"] > button:nth-child(2)","\"targeting\":\"DENIED\"","#Modal:has(.DlgCGU)",".DlgCGU .DlgCGUBtn",".DlgCGU .DlgCGUBtn button.Red","UserAgreement=0",".navbar-privacy","nav.navbar-privacy .privacy-continue","#generic-modal .privacy-accept","nav.navbar-privacy",".cookie-banner[data-block-name=\"cookie-banner\"]",".cookie-banner[data-block-name=\"cookie-banner\"] .alert-close",".cookie_info",".cookie_info > span.cookie_ok","section[aria-label=\"Cookie preferences\"]","xpath///section[@aria-label=\"Cookie preferences\"]//button[normalize-space()=\"Cookie Settings\"]","div[role=\"dialog\"][aria-labelledby=\"consent-settings-title\"]","xpath///label[contains(., \"Necessary and functional cookies\")]//input[@name=\"cookie-tier\"]","div[role=\"dialog\"][aria-labelledby=\"consent-settings-title\"] button:not([aria-label])","#app div:has(> div > img[src*='/illustrations/cookie.'])","xpath///div[@id='app']//div[div/img[contains(@src, '/illustrations/cookie.')]]","xpath///div[@id='app']//div[div/img[contains(@src, '/illustrations/cookie.')]]//button[normalize-space(.)='Mina val']","input[name='privacySettings']","input[name='privacySettings']:checked","xpath///div[@id='app']//div[div/img[contains(@src, '/illustrations/cookie.')]]//button[normalize-space(.)='Jag godkänner']",".privacy-license-bar",".privacy-license-bar .privacy-btn-wrapper","div:has(> div > div > div[role=alert] > a[href^=\"https://policy.medium.com/medium-privacy-policy-\"])",".GDPRPanel-module-root",".GDPRPanel-module-root .GDPRPanel-module-dismiss","dialog.cookie-banner","dialog.cookie-banner .customise-cookie","dialog.cookie-banner button.reject","dialog.cookie-dialog button.save","dialog.cookie-dialog .toggle-control.on:not(.disabled)","div.z-notification:has(a[href*='mentimeter.com/cookie-policy'])","div.z-notification a[href*='mentimeter.com/cookie-policy']","div.z-notification:has(a[href*='mentimeter.com/cookie-policy']) > button","has_approved_cookie_policy","div[role=region][aria-label='Cookie consent']","div[role=region][aria-label='Cookie consent'] button","nia_consent_seen=1","dialog.consent-dialog .consent-settings .consent-category input[data-category]","dialog.consent-dialog","dialog.consent-dialog .consent-wrapper > .consent-buttons > .consent-button-secondary","dialog.consent-dialog .consent-settings.active","dialog.consent-dialog .consent-category input[type=checkbox]:checked:not([disabled])","dialog.consent-dialog .consent-settings .consent-buttons > .consent-button:not(.consent-button-secondary)","xpath///div[@role='dialog' and @aria-modal='true']//div[following-sibling::div[@aria-hidden='true'][.//div[@role='button' and @aria-disabled='true']]]/div[@role='button' and @tabindex='0']","#missatge_cookie","#missatge_cookie #rebutjar","avis=false","[data-component-id=\"cookie\"]","[data-component-id=\"cookie\"] [data-id=\"refuse\"]","select_cookie=1","cookie_control=0|0|0","div[aria-label=\"Cookie Policy Banner\"]","dialog.cookieconsent__dialog",".cookieconsent__base[data-component=\"cookieconsent\"]",".cookieconsent__buttonAcceptNecessary","consent_choice=",".cookie-modal.open",".cookie-modal.open .cookie-box",".cookie-modal.open .btn-box .simple-btn.cancel",".infoBarCookies .cookieSpan",".infoBarCookies",".infoBarCookies img",".cookie-consent-banner__backdrop",".cookie-consent-banner .cookie-consent-banner__btn",".cookie-consent-banner, .cookie-consent-banner__backdrop","#avisoUsoCookies","#avisoUsoCookies .configurar-cookies","#cookies-modal .cookies-btn-guardar","#cookies-modal input[id^=check-]:checked:not(:disabled)","TRABAJO_POLICYv2=true","TRABAJO_GA=","#cookie-overlay","#cookie-bar #cookieButtonSome","mrvdk_cookies_ads=false","#consent-tracking .btn-necessary","\"marketingCookie\":false","#mde-consent-modal-container","#mde-consent-modal-dialog","#mde-consent-modal-dialog .mde-consent-decline-btn","mdeConsentData=","[role='region'][aria-label='Cookie consent']","xpath///div[@role='region'][@aria-label='Cookie consent']//button[normalize-space(.)='Reject']","[role='dialog'][data-diagnostic-boundary='modal-shell'] button[aria-label='Close']","#cookie-confirm","#cookie-confirm a[href*='cookieConfirmClose2']","#cookie-banner-wrapper","#cookie-banner-wrapper #cookie_banner_save","#cookie-banner-wrapper input[type=checkbox]:checked:not(:disabled)","analytical_cookie_consent=0","third_party_cookie_consent=0",".cookie-consent__container",".cookie-consent__container .cookie-consent__button-container",".cookie-consent__container .cookie-consent__button-container .button--ghost",".cookie-consent__container .cookie-consent__consent-switch",".cookie-consent__cookie-information:not(:last-child) .cookie-consent__consent-switch input:checked",".cookie-consent__scroll-on-mobile ~ .cookie-consent__button-container .button--ghost","_cookieConsent=none",".cookies:has(> #agreeButton)",".cookies > #agreeButton","mq-alert-cookies",".v-cookie-bar",".v-cookie-bar__initial-state .c-button.--secondary",".v-cookie-bar__settings",".v-cookie-bar__settings input[type=checkbox]:checked:not(:disabled)",".v-cookie-bar__settings .u-text-center .c-button","#cmp-banner-sdk",".cmp-sdk-container","#cmp-reject-all-handler",".js-cookie-consent",".js-cookie-consent #customize",".js-cookie-consent #rejected","laravel_cookie_consent=rejected",".cookies-policy .cookies-policy-close",".cookies-policy",".cookie-new-bg","#cookie-popup-short","#cookie-popup-short .manage-cookies","#cookie-popup-detailed .save-settings","#cookie-popup-detailed input.cookie-toggle:checked","xpath///div[@role='dialog'][.//h2[normalize-space()='Cookie Settings']]","xpath///div[@role='dialog'][.//h2[normalize-space()='Cookie Settings']]//button[normalize-space()='Allow All']","xpath///div[@role='dialog'][.//h2[normalize-space()='Cookie Settings']]//button[normalize-space()='Customise']","xpath///div[@role='dialog'][.//h2[normalize-space()='Cookie Settings']]//button[normalize-space()='Necessary Only']","_consent=essential","#onetrust-banner-sdk",".privacy-confirmation",".privacy-confirmation .pc-buttons",".privacy-confirmation [data-cy=accept-core-button], .privacy-confirmation .pc-buttons > button.ui-parts-button-fill:not([data-cy])","dialog[data-test=\"common-consent\"]","#nlportal-cookie-consent .modal","dialog[data-test=\"common-consent\"] [data-test=\"consent-reject-all\"], #nlportal-cookie-consent .cookie-consent-modal-static-buttons > button","dialog[data-test=\"common-consent\"] [data-test=\"consent-reject-all\"], #nlportal-cookie-consent .cookie-consent-modal-static-buttons > button:nth-child(2)","dialog[data-test=\"common-consent\"], #nlportal-cookie-consent .cookie-consent-modal-static-buttons","#__next div.fixed.inset-0.bg-slate-700","xpath///div[@id='__next']//div[contains(@class, 'inset-0')]//button[normalize-space(.)='Cookie Settings']","xpath///div[@id='__next']//div[contains(@class, 'inset-0')]//div[normalize-space(.)='Manage Cookies']","xpath///div[@id='__next']//div[contains(@class, 'inset-0')]//button[normalize-space(.)='Allow Selection']","localConsent=true",".cookie-policy-wrapper .cookie-policy-content",".cookie-policy-wrapper #declineCookies","cookies_policy=analyticsCookies%3Doff%26functionalityCookies%3Doff","div#cookieWarning","a#btnCookiesDenyAll","button[aria-label='Close cookie banner']","cookie-banner","[data-show-cookie-banner=\"true\"]","[data-show-cookie-banner-overlay=\"true\"]","[data-show-cookie-banner=\"true\"], [data-show-cookie-banner-overlay=\"true\"]","[class*=ConsentManager]","[class*=ConsentManager_cookieBar]","xpath///button[contains(@class, \"ConsentManager_cookieBarButton\") and contains(., \"weigeren\")]","#cookie-banner #reject-cookies","#cookie-banner.nhsuk-cookie-banner","#cookie-banner [data-qa=\"cookie-banner-close\"]","#cookie-banner [data-qa=\"cookie-banner\"]",".cookies:has(.closecookies)",".cookies .closecookies","div.fixed.opacity-100 button[aria-label='Toggle Essential cookies']","div.fixed.opacity-100:has(button[aria-label='Toggle Essential cookies']) button[aria-label='Close']","#cookiebar #acceptallpolicies","form input[name=cookiepolicy][value=THIRDPARTY]","form input[name=cookiepolicy]:checked:not(:disabled)","form:has(input[name=cookiepolicy]) button[type=submit]","#cookiebar a[href*='Privacy_en_cookies/Cookies']","#CookieReportsPanel #CookieReportsBanner .wscrOk2","#CookieReportsBanner .wscrSwitch input[type=checkbox]:checked:not([disabled]) + label","#CookieReportsBanner .wscrOk2","wscrCookieConsentShared=1=true&2=false&3=false&4=false&5=false","[role=dialog] #cookie-accept-all-secondary","[role=dialog] #cookie-accept-all-secondary + button","consent_cookie=necessary","nwhlit-gdpr-banner",".ntv-user-notification-container",".ntv-user-notification-container .ntv-lgpd-consent-accept","#consent.container-banner-cookie .consentOk","consent=",".cookie-control",".cookie-control [data-cc-capture] button[name=\"save\"]",".cookie-control .cc-capture__message",".cookie-control [data-expandable-trigger]",".cookie-control input[name=\"cookie_control_optin_level[]\"]:checked","cookie_control_optin_level=0",".bar-inner",".bar-inner > button","isPolicyCookieForAllPage=1",".nutri-consent-dialog","xpath///div[contains(@class, 'nutri-consent-dialog') and not(ancestor::*[@id='nutri-consent-shell'])]","xpath///div[contains(@class, 'nutri-consent-dialog') and not(ancestor::*[@id='nutri-consent-shell'])]/div/button[1]","xpath///div[@role='dialog' and .//button[@role='switch']]/div[last()]/div/button[1]","nutri_consent_v1=","[class^='cookies_cookies__']","[class^='cookies_cookies__'] [class^='cookies_close__']","xpath///button[contains(., 'Imposta le tue preferenze')]","input[data-part='checkbox-input'][name='analytics']","input[data-part='checkbox-input'][name='analytics']:checked","input[data-part='checkbox-input'][name='marketing']:checked","input[data-part='checkbox-input'][name='marketing']","xpath///button[contains(., 'Salva le mie impostazioni')]","cookie_consent=a%3D0%26m%3D0",".cookie-modal__overlay","#cookie-banner #cookie-banner-open-modal",".cookie-modal__content #cookie-modal-reject",".cookie-banner:has(.cookie-banner__close)",".cookie-banner .cookie-banner__close",".cookies-agreement-notification,.modal-new:has([data-module=SetupCookies])",".cookies-agreement-notification",".cookies-agreement-notification .cb_setup","[data-module=SetupCookies]","[data-module=SetupCookies] input[type=checkbox]:checked:not(:disabled)","[name=button_save_choice]","#cookiePolicy > menu","aside:has(#featureSwitch_necessary)","#featureSwitch_necessary","xpath///aside[.//*[@id='featureSwitch_necessary']]//button[contains(., 'Dostosuj')]","#featureSwitch_marketing","#featureSwitch_marketing[data-state='checked']","xpath///aside[.//*[@id='featureSwitch_necessary']]//button[contains(., 'Potwierdź wybór')]","privacy2=necessary","#gdpr-selection-screen","#gdpr-selection-screen #gdpr-permissionlevel-1","#gdpr-selection-screen #gdpr-screen-content","#gdpr-selection-screen .button-container button","MascGdrpPermission=1","section.cookie-note[role=region] > button","section.cookie-note[role=region]",".fn-cookiewall-container, .fn-cookiewall-banner-container",".fn-cookiewall-container",".fn-cookiewall-container .cookiewall--reject-btn",".fn-cookiewall-container .cookiewall--pre-submit-btn",".fn-cookiewall-container .cookiewall--submit-btn",".fn-cookiewall-banner-container",".fn-cookiewall-banner-container .cookiewall-banner-close",".modal--cookie-consent",".modal--cookie-consent #cookies-tracking",".modal--cookie-consent #cookies-tracking:checked",".modal--cookie-consent button.btn-gray","oc_allow_tracking=0","#alert_cookies","#alert_cookies #alert_cookies_close","div.b-cookies-informer","div.b-cookies-informer__nav > button:nth-child(1)","div.b-cookies-informer__switchers","div.b-cookies-informer__switchers input:not([disabled])","div.b-cookies-informer__nav > button",".cookie-popup",".cookie-popup .cookie-popup__button","[aria-labelledby=cookieConsentTitle]","[aria-labelledby=cookieConsentTitle] button[aria-haspopup=dialog] + button","consent=rejected","#cookie-consent .cookie-all__btn","#cookie-consent .cookie-consent__switch.active:not(.always_on)","#cookie-consent .cookie-selection__btn","cookie_consent_essential=true","cookie_consent_marketing=true",".o5-dynamic-alerts__container:has(a[href*=\"privacy-policy\"])",".o5-dynamic-alerts__container:has(a[href*=\"privacy-policy\"]) .o5-dynamic-alerts__close","#id01.w3-modal","#id01.w3-modal button[onclick*=\"setCookie('polityka'\"]","#orbys-cookies","#orbys-cookies .occ-btn","#consent-manager-modal","#consent-manager-modal #cookies-consent","#consent-manager-modal [role=dialog]","#cookies-consent label[role=checkbox]:has(input:checked)","#consent-manager-modal [class*=modal_buttons] button[type=submit]","osf-cookie-consent-banner","osf-cookie-consent-banner p-message","#footerCurtainCookie","#footerCurtainCookie .footerCookieLink","SL_cookie=NO",".cookie-manager",".cookie-manager .cookie-notice.open",".cookie-notice button.owid-btn--outline-dark-blue.cookie-notice__button",".js-data-prefs-dialog",".js-data-prefs-dialog #data-prefs-form","#data-prefs-form button[type=submit][value=save]","#data-prefs-form input.toggle:checked + label.toggle-label","allowed_cookies_analytics=0","allowed_cookies_functional=0","allowed_cookies_targeting=0","#ccpm","html.show--consent #ccpm .cm__btn[data-role=all]","#ccpm .cm__btn[data-role=show]","#ccpm .pm__btn[data-role=save]","#ccpm .pm input.section__toggle:checked:not(:disabled)","#cookie-consent ~ .banner-shadow","#cookie-consent .cc-window[aria-describedby=\"cookieconsent:desc\"]","#cookie-consent, #cookie-consent ~ .banner-shadow",".pt-snackbar--policy",".pt-snackbar--policy .pt-action-policy button","footer .ccpabanner","#bandeaucookie","#bandeaucookie #cookieOk",".cookie-consent-wrapper",".cookie-consent-wrapper a[color=transparent]","input[name=ga-cookies]","input[name=ga-cookies]:checked, input[name=fbq-cookies]:checked","[class*=CookieConsentModal__ButtonContainer] a:not(.cancel-btn)","cookieconsent=0",".cc-policy-overlay",".cc-policy",".cc-policy .cc-settings","consent=S.false-T.false","pekao-cookies","pekao-cookies .cookies-wrapper","pekao-cookies .cookies-button button","np24Cookies=","[data-ui-test=pm-cookie-banner]","[data-ui-test=pm-cookie-banner-decline-button]","pm_cookie_consent_level=1",".consent-dialog-root",".consent-dialog-root .allow-selection-btn",".consent-dialog-root .p-inputswitch:not(.p-disabled) input:checked","#cookies-info .btn-cookie-close","cookieInfoSZG=true",".cookie-consent-popup .cookie-consent-accept",".cookie-consent-popup .cookie-consent-accept .elementor-button","cookie_consent=accepted",".BusinessCookieConsent",".BusinessCookieConsent [data-id=cookie-consent-banner-buttons]","[data-id=cookie-consent-banner-buttons] > div:nth-child(2) button","#cookieMessage[data-cookie-boundary]",".cookie-bg",".cookie-bg .cookie-inner .cookie-btn--accept",".cookie-bg .cookie-inner",".cookie-bg .personalise-btn",".cookie-bg form .cookie-list",".cookie-bg form .cookie-item input[type=checkbox]:checked:not([disabled])",".cookie-bg form button[type=submit]","gdpr-ga=false","gdpr-fbp=false","div.cookies > .grid-container > span.icon-cross","div.cookies.active","div.cookies span.icon-cross","cookies=cookies","#cookies-consent","#cookies-consent .cookies-consent-banner","#cookies-consent .cookies-consent-banner__link[onclick*=openConfiguration]","#cookies-consent .cookies-consent-configuration__reject","[data-testid=cookieBar]",".notification-bar.cookie-consent",".notification-bar-mobile.cookie-consent","[data-testid=adConsentModal]","[data-testid=adConsentDisagreeButton]","[data-testid=cookieBarRejectButton]",".notification-bar-mobile.cookie-consent.remodal-is-opened .cookie-consent-reject","[data-testid=cookieBarRejectButton], .notification-bar.cookie-consent .cookie-consent-reject","plex_tv_cookie_consent=2","#cookie-consent button","#cookie-consent input[type=checkbox]:checked:not(:disabled)","plosCookieConsentStatus=false","#cookieConsentPanel","#cookieConsentPanel #acceptCookiesButton","[data-testid=cookie-consent-bar-desktop], [data-testid=cookie-consent-bar-mobile]","[data-testid=manage-cookies-button-desktop]","[data-testid=manage-cookies-button-mobile]","[data-testid=cookie-consent-modal]","[data-testid=cookie-consent-modal] input[type=checkbox]:checked","[data-testid=cookie-consent-save-button]","pmo_c_acc=true","pmo_c_mark=true","#notification-stack > div:has(> header > [style*='ui-icons-lock.svg'] ~ button)","#notification-stack header:has([style*='ui-icons-lock.svg']) button","#notification-stack header:has([style*='ui-icons-lock.svg'])","#cookieBanner.cbShort","#cookieBanner.cbShort .cbCloseButton","#cookieBanner #cookieBannerContent","#cookieBanner #cookieBannerContent, #globalCookieBanner","#globalCookieBanner .js-customizeGlobalCookies","#cookieBanner [data-label=accept_essential]","#cookieBanner button.cbSecondaryCTA","#cookie-form","#cookie-form .reject","_cookieNoticeSettings=%7B%22performance%22%3Afalse%2C%22targeting%22%3Afalse%2C%22analytic%22%3Afalse%7D","xpath///li[contains(@class, 'ToastRoot')][contains(., 'cookie banner')]","xpath///li[contains(@class, 'ToastRoot')][contains(., 'cookie banner')]//button[@data-radix-toast-announce-alt='Close']","xpath///li[contains(@class,'ToastRoot')][contains(., 'cookie banner')]","xpath///li[contains(@class,'ToastRoot')][contains(., 'cookie banner')]//button","pnl-cookie-wall-widget","CookiePermissionInfo",".alert .accept-cookies,form.js-cookies",".alert:has(.accept-cookies)","form.js-cookies button","form.js-cookies input[type=checkbox]","form.js-cookies input[type=checkbox]:checked:not(:disabled)","form.js-cookies button[type=submit]",".alert:has(.accept-cookies) a[href='/account/cookies']","#cookiesPopup","#cookiesPopup button.MuiButton-outlined","#cookiesPopup .MuiSwitch-root","#cookiesPopup button","#tc-banner","#tc-consent #tc-banner","#tc-banner .tc-accept-btn",".tc-checkbox:checked:not([disabled])","UserConsentedToTastyCookies=[\"nodvandiga\"]","#consentManager .privacy-toast-holder","#consentManager .privacy-toast-message","#consentManager .privacy-toast-message__button.outline","xpath///footer[contains(@class, 'cookie-preferences__footer')]/button[contains(., 'Reject all')]",".cookie-preferences-dialog",".cc-window.cc-type-info[aria-describedby=\"cookieconsent:desc\"] .cookieconsent__dismiss",".cc-window[aria-describedby=\"cookieconsent:desc\"] .cookieconsent__dismiss","div.cookie:has(a.cookie-okay-button)","div.cookie a.cookie-okay-button",".consent:has(> .consent-body .consent-buttons)",".consent > .consent-body .consent-buttons > .btn-outline-secondary",".consent > .consent-body .consent-buttons",".ReactModalPortal",".consent-settings-modal .consent-switchers",".consent-settings-modal .consent-switchers input[type=checkbox]:checked:not([disabled]) + label",".consent-settings-modal .consent-settings-modal-content > .consent-buttons > .btn-primary","[data-testid=\"cookie-consent-sticky-footer\"]","[data-testid=\"cookie-consent-sticky-footer\"][aria-hidden=\"false\"]","[data-testid=\"cookie-consent-sticky-footer\"] button[aria-label]:first-child","[data-testid=\"_cookie_modal_test\"]","[data-testid=\"_cookie_modal_test\"] label:has(input[type=\"checkbox\"]:checked)","[data-testid=\"_cookie_modal_test\"] button[aria-label=\"button-pmui\"]","\"analytics_storage\":\"denied\"",".cookies .cookies__container",".cookies .cookies__close button.cookies__button","cookieAgreements=true","#popup.cookie-popup","#popup.cookie-popup #close-popup",".gdpr[data-gdprservice]",".gdpr[data-gdprservice]:not(.hide)","#cookie-banner #cookie-banner-statistics","#cookie-banner-preferences:checked","#cookie-banner-preferences","#cookie-banner-statistics:checked","#cookie-banner-statistics","#cookie-banner button[onclick*=\"'selected'\"]","RDOPRIVACY=%5Btrue%2Cfalse%2Cfalse%5D","#__rptl-cookiebanner #__rptl-cookiebanner-reject","#accept_cookie_banner .btnAcceptCookie","#accept_cookie_banner","#accept_cookie_banner > span.cursorPointer",".DialogHandlerContainer.visible:has(.cookie-dialog)","#cookiesStrip:has([data-testid='accept-cookies'])",".DialogHandlerContainer.visible:has(.cookie-dialog), #cookiesStrip:has([data-testid='accept-cookies'])","#cookiesStrip [data-testid='skip-cookies']","span.cookie-option-large>div>span.link-no-decoration.gui-text",".cookie-dialog form .CookieConsentOption input[type='checkbox']:not([name='permanent']):checked",".cookie-dialog button[type='submit']",".r-cookie","#cookies .cookies-pop-up","#cookies .cookies-options-btn-item[data-options], .r-cookie #btnHideCookie","#cookies .cookies-pop-up.show, .r-cookie","#cookies .cookies-pop-up.show","#cookies .cookies-options-btn-item[data-options='1']",".r-cookie #btnHideCookie","[bundlename=reddit_cookie_banner]","#data-protection-consent-dialog rpl-modal-card > button.button-primary","#data-protection-consent-dialog rpl-modal-card > button.button-secondary","eu_cookie={%22opted%22:true%2C%22nonessential%22:false}","#cookiebanner","#cookiebanner #acceptNecessaryCookiesBtn","refbConsent={%22categories%22:[%22necessary%22]%2C","%22consent_date%22:1","#cb_wrapper-std #overlay-std","#cb_wrapper-std #cookieApiData","#cb_wrapper-std #overlay-std #userSelect","#cb_wrapper-std #userSelect","#footer > .container > .d-flex > button.btn-outline-primary","div:has(> button#cookieBar-button)","#cookieBar-button","#cookie-consent-container[style*='visibility'] #cookie-banner","#cookie-banner .cookie-banner-preferences-btn","#cookie-consent-detail","#cookie-consent-detail .modal-content-agree-to-preference-btn","#clawackdiv","#clawackdiv > img[src*='iconClose']",".cookiebar",".cookiebar .cookiebar__button",".cookiebar .cookiebar__link",".cookiebar .cookiebar__form input[type=checkbox]",".cookiebar .cookiebar__form input[type=checkbox]:checked:not(:disabled)","cookie_consent_video=no",".rc-notice:has(a[href$='/cookies-policy'])",".rc-notice a[href$='/cookies-policy']",".rc-notice:has(a[href$='/cookies-policy']) .rc-notice__actions button[data-slot=secondary]",".rc-notice:has(a[href$='/cookies-policy']) .rc-notice__description button",".rc-modal input[name=adData]",".rc-modal input.rc-checkbox__input:checked",".rc-modal:has(input[name=adData]) .rc-modal__footer button[data-slot=primary]","third_party_ad_storage_consent%22%3Afalse","privacy_settings=",".gdpr-alert .gdpr-alert__close",".gdpr-alert .gdpr-alert__overview","#cookiePopUp","#manageCookieSettingsPopUp","#cookiePopUp[data-control=cookies]","#cookiePopUp [data-bs-target='#manageCookieSettingsPopUp']","#decline-cookies-button","cookie_consents=",".gdpr-wrapper > .gdpr",".gdpr-wrapper > .gdpr .button-icon.close button",".gdpr-wrapper > .gdpr .button-icon:not(.close) button",".gdpr-wrapper > .gdpr .container-select",".gdpr-wrapper > .gdpr input[name=gdprType][value=byAnalitic]:checked",".gdpr-wrapper > .gdpr input[name=gdprType][value=byAnalitic] + label",".gdpr-wrapper > .gdpr input[name=gdprType][value=byMarketing]:checked",".gdpr-wrapper > .gdpr input[name=gdprType][value=byMarketing] + label",".gdpr-wrapper > .gdpr .container-select ~ .structure-row .button-main button","gdpr=[]","#cookie_container","#cookie_container #accept_cookies_btn",".cookie-overlay .cookie-consent .cc-controls",".cookie-consent .cc-controls .custom-button.--secondary-option + .custom-button.--secondary-option","rittalCC=1",".cookie-banner-wrapper",".cookie-banner-wrapper .cookie-banner",".cookie-banner-wrapper button.btn-secondary-lg","RBXcb",".MuiDrawer-paperAnchorBottom a[href*=\"/info/privacy\"]",".MuiDrawer-paperAnchorBottom [class*=\"-Grid-root-buttons\"] button.MuiButton-outlined","GoogleAnalytics=false","#cookie-policy-info","div.cookie-btn-box > div[aria-label=\"Reject\"]",".cookie-policy-lightbox-bottom > div[aria-label=\"Save Settings\"]","#gdpr-notification","#gdpr-notification #banner-link-preferences","#banner-link-preferences","#cookie-modal .cookie-modal-content","#cookie-modal-input:checked","#cookie-modal-input","#cookie-modal-dismiss","gdpr_accepts_cookies=false","[role=dialog] form #cookie_consent_accept_all_button","[role=dialog] form:has(#cookie_consent_accept_all_button) button[type=button]","[role=dialog] form input#analytical","[role=dialog] form input#analytical:checked","[role=dialog] form:has(input#analytical) button[type=submit]:not(#cookie_consent_accept_all_button)",".cookie-consent .cookie-close",".cookie-consent.is-show .cookie-close","cookie=true","rspb-cookie-banner","rspb-cookie-banner .buttons button.btn-light","rspb-cookie-banner [data-testid=\"options\"]","rspb-cookie-banner button[label=\"Save settings\"]","RSPB.AllowMarketingCookies=No",".cookies-banner-shown","#ConsentBar","#ConsentBar [data-js--cookie=\"cookies-accept-functional\"]","#gdprconsent.gdprcontainer","#gdprconsent .gdprbutton a","gdpr-consent=0","script[src*='consent.cookiebot.com/uc.js']","#cookiebanner #DeclineAll","statistics:false%2Cmarketing:false","#cookie-container #cookie-confirm-btn","cookies-confirm=true","#cookie-popup-with-overlay","#cookie-popup-with-overlay [data-ref='cookie.no-thanks']","RY_COOKIE_CONSENT","div.cookie-bar",".cookie:has(.js-cookie-close)","html.show-cookie .cookie .js-cookie-close","cookieAgree=1",".ConsentBanner",".ConsentBanner .buttonGroup button.setting",".ConsentBanner .buttonGroup",".CookieSetting .CookieSettingFooter .saveBtn",".CookieSetting .switchBtn.active:not([disabled])","ads_optout=1","sa_optout=1","dc_optout=1","#cookie-window","#cookie-window #cookie-preview-accept","#cookie-window, #cookie-message","#popup-notice","#popup-notice .popup__close","saturdaysnyc-notice=1","#kakrutan","#kakrutan scb-button[value='inget']",".cc-window.cc-type-info[aria-describedby=\"cookieconsent:desc\"] .cc-dismiss","body.cookie-overlay","xpath///div[contains(@class, 'MuiBackdrop-root')][.//h1[contains(., 'Your Privacy Matters to Us')]]","xpath///div[contains(@class, 'MuiBackdrop-root')][.//h1[contains(., 'Your Privacy Matters to Us')]]//button[normalize-space(.)='Reject Optional']","xpath///div[contains(@class, 'MuiBackdrop-root')][.//h1[contains(., 'Your Privacy Matters to Us')]]//button[contains(normalize-space(.), 'MANAGE PREFERENCES')]","xpath///div[contains(@class, 'MuiBackdrop-root')][.//h1[contains(., 'Manage Preferences')]]//button[normalize-space(.)='Save Preferences']","\"functional\":false","\"performance\":false","\"personalization\":false",".js-cookie-modal",".js-cookie-modal [data-cookie-button-type=\"rejectCookies\"]",".js-cookie-modal.show-modal",".js-cookie-modal [data-cookie-button-type=\"configureCookies\"]","useMarketingCookies=false","[data-qa=\"GDPRBanner-Container\"]","[data-qa=\"GDPRBanner-Container\"] [data-qa=\"GDPRBanner-Button\"]","#panelAsk","#panelAsk #btnAcceptAllCookies","#content-alert-cookie","#content-alert-cookie #truste-consent-required2","cookie_pi_accept=permit 1","cookie_pi_accept=permit 1,2","#cookieContainer #cookies","#cookieContainer #cookies .cookies_inner button[onclick*='Rechazar']","%7E%7Cparcial","#cookie-info","#cookie-info .button-row button.btn-secondary","#cookie-info #no-ad-cookies","#cookie-info form button.save-button",".sw-cookie=1",".l-cookie.js-cookie",".l-cookie.js-cookie button",".l-cookie.js-cookie.is-show",".cookie-consent[data-cookieconsent], .gdpr-tab",".cookie-consent[data-cookieconsent], .gdpr-tab #gdpr_tab_content","__hs_opt_out=","__hs_opt_out=yes","[class*=\"cookie-consent-required\"]","html[data-cookie-consent-required] [data-testid=\"accept-all-cookie-button\"]","[data-testid=\"accept-all-cookie-button\"]","body[data-scroll-locked]","[data-testid=\"customize-cookie-button\"]","[data-testid=\"confirm-settings-cookie-button\"]",".lgpd-tooltip",".lgpd-tooltip .lgpd-tooltip__button","[data-testid=\"cookie-banner\"] button:has(+ button)","dialog[open]:has(input[name^=\"cookiesetting.\"])","dialog[open] input[name^=\"cookiesetting.\"]:checked:not([disabled])","dialog[open]:has(input[name^=\"cookiesetting.\"]) > div > div.p-4 > button","body > div[class*=_shein_privacy]","body > div[class*=_shein_privacy] > div:nth-of-type(2) > div:nth-of-type(4) > div:nth-of-type(3)",".cmp-cookies-notification",".cmp-cookies-notification .cmp-cookies-notification__btn-cookie-accept","#cookie-bar .cb-enable,[class^=\"app_gdpr--\"] button","#pnlCookieAcceptance","#pnlCookieAcceptance #divCookiesManage","aside[x-data=\"cookieConsent\"]","#shopify-pc__banner, aside[x-data=\"cookieConsent\"] > div.opacity-100","#popinCookies .panelSimple","#cookieWrapper #popinCookies","#popinCookies #disagree_button, #cookieWrapper #popinCookies > [onclick*='refuse_all']","#popinCookies.fadeInDown #disagree_button, #cookieWrapper #popinCookies > [onclick*='refuse_all']","rgpd_cookies=1,0,0","section.cookie-banner","section.cookie-banner .cookie-content > .btn-toolbar","xpath///body/div[span/a[contains(@href, 'cookie-policy')]]/button","xpath///body/div[span/a[contains(@href, 'cookie-policy')]]/button[normalize-space(.)='Endast nödvändiga']","cookieconsent_dismissed=dismissed","custom-cookie-consent#cookieBubble.banner-show","custom-cookie-consent#cookieBubble #configureBtn","custom-cookie-consent#cookieBubble.banner-show #configureBtn",".custom-cookie-modal #acceptNecessaryBtn","[data-testid=\"cookie-wall\"]","[data-testid=\"cookie-wall\"] .cookie-bar__footer button[data-id=\"0\"]","acceptCookies=0","skv-cookie-banner","SKVCookieAllow=strictlyNecessary","[data-test-id=cookie-consent-banner]","[data-test-id=cookie-consent-banner] #accept-necessary-cookies-button","cookie-accept-necessary=accepted","#app > div:has(> div:last-child > button:first-child + button:last-child)","#app > div:not(:has(input[role=switch])) > div:last-child > button:last-child:not(:first-child)","#app > div:has(input[role=switch]) > div:last-child > button:first-child","#app > div:has(input[role=switch]) input[role=switch][aria-checked=true]:not([disabled])","_s.cookie_consent=marketing=0:analytics=0","[class*='style_floatingWrapper'] img[alt='floating-cookie']","[class*='style_floatingWrapper']","[class*='style_floatingWrapper'] button[class*='style_buttonClose']",".sm-alert[data-cookie^='cookie.disclaimer']",".sm-alert.is-visible[data-cookie^='cookie.disclaimer'] .sm-alert__button","disclaimer=closed",".m-gdpr-banner",".o-overlay--gdpr",".m-gdpr-banner .js-m-gdpr-banner__button-manage",".m-gdpr-banner.state-m-gdpr-banner--visible",".m-gdpr-settings .js-m-gdpr-settings__button-custom",".m-gdpr-settings input:checked:not(:disabled)","#cookiesModal #cookiesModalCloseBtn","#cookiesModalCloseBtn","#cookie-consent[data-testid=cookie-consent-banner]","#cookie-consent button[\\@click*=setEssentialCookie]","#cookie-consent-message","#cookie-consent-message #cookie-consent-reject","#cookie-consent-reject","cookieconsent_status=0",".plug-gdpr-wrapper.js-gdpr-wrapper",".plug-gdpr-wrapper.js-gdpr-wrapper .js-gdpr-button",".plug-gdpr-wrapper--show.js-gdpr-wrapper","[aria-describedby=\"cookieconsent:desc\"], .cc_overlay_bg","#cookies-law-info-bar","#cookies-law-info-bar #cookies-law-info-content button","#js-cookie-notification",".bootbox.modal:has(#btnCookiesAcceptSelected)","#btnCookiesAcceptSelected","#chkCookiesStatistics:checked, #chkCookiesSettings:checked","cookies_allowed=required","#modal button[aria-label=\"Reject all non-essential cookies\"]","div.fixed.inset-0:has(.lucide-cookie)","xpath///div[contains(@class, 'inset-0')]//button[contains(., 'Refuser tous')]","#cookie_initial_modal","#cookie_initial_modal #jss_open_settings_modal","#cookie_settings_modal","#cookie_settings_modal input.check-all:checked","#cookie_settings_modal #jss_consent_checked","#cookie_initial_modal, #cookie_settings_modal","dialog[class*=\"CookieModal-module\"]","dialog[class*=\"CookieModal-module\"] button[class*=\"__secondaryButton\"]","[role=\"dialog\"] [class*=\"SettingsModal-module\"]","[role=\"dialog\"] [class*=\"SettingsModal-module\"] input[type=\"checkbox\"]:checked","[role=\"dialog\"]:has([class*=\"SettingsModal-module\"]) [class*=\"__footer\"] button","targTK=false","#cookiesPermission","#cookiesPermission #cookiesClose","#banniere_cookies","#banniere_cookies span[onclick]","[data-test=cookie-consent-modal]","[data-test=cookie-consent-modal] [data-test=cookie-consent-decline-all]","[data-test=cookie-consent-modal] [data-test=cookie-consent-preferences]","[data-test=cookie-consent-settings-decline-all]","surfshark-consent-state=a:0|m:0",".CookieConsent__root",".CookieConsent__root .CookieConsent__modal",".CookieConsent__root button[data-consent-action=reject-all], #CookieConsent_reject_all","\"improved_experience\":false,\"partners\":false","#cookie.alert--cookie","#cookie.alert--cookie[sy-alert]","#cookie.alert--cookie.alert--active","#cookie.alert--cookie button.alert-close","synergy.alert.cookie=true",".cookie-bar .cookie-box",".cookie-bar .cookie-box .cookie-bar-buttons",".cookie-bar .cookie-box .refuse-all",".cookie-bar .cookie-box .cookie-bar-close","#cookieChoiceInfo","#cookieChoiceInfo #cookieChoiceLearnMore","[id$='_ManageCookiesContent'] input[name$='BtnConfirmChoices']","[id$='_ManageCookiesContent'] input[type=checkbox]:checked","analyticsCookieConsent=n",".cookies-drawer-wrapper",".cookies-drawer-wrapper .btn-config",".cookies-config-consent-modal .btn-reject","analytics_storage=denied","#coiOverlay","#coiOverlay #declineButton","#coiOverlay.coi-visible","ts_cookie_choice=","%22consents_denied%22%3A%5B%22cookie_cat_functional",".telcel-banner-aviso-cookies",".telcel-banner-aviso-cookies #acepto-cookies","#myModal.showmodal","#myModal.showmodal .showmodal-close","div:has([href=\"cookiePrivacyLink\"]) + div:has(> [role=button][aria-label])","div:has([href=\"cookiePrivacyLink\"]) + div:has(> [role=button][aria-label]) > [role=button][aria-label]:nth-child(2)","privacy_setting_detail=%7B%22adsChoice%22%3A%220","[aria-label=consent-banner]","xpath///button[contains(., 'Reject all')]","interactionCount=1","#tsla-reject-cookie","tsla-cookie-consent=rejected","[data-testid=\"cookies-banner\"]","[data-testid=\"cookies-banner\"] .cookies-banner__close-icon-wrapper","[data-testid=\"cookies-banner\"] .cookies-banner__description","[data-testid=\"desktop-close-button\"]","[data-testid=\"cookies-banner\"] .d-none-desktop .cookies-banner__close-icon-wrapper",".cookie-popups__container",".cookie-popups__first-consent-popup","[data-test-id=\"cookie-manage-settings-button\"]",".cookie-popups__preferences-popup",".cookie-popups__advertising-toggle:checked","[data-test-id=\"cookie-advertising-slider\"]","[data-test-id=\"cookie-save-preferences-button\"]","lts-cookie-consent=1","#user-consent","#user-consent .page.main button.manage","#user-consent .page.main","#user-consent .page.secondary","#user-consent .page.secondary input[type=checkbox]:checked:not([disabled])","#user-consent .page.secondary button.save","\"marketing\":\"denied\"","#consent-banner button[data-testid='close-button']","[data-callback=\"accounts/hide-banner/CookiesBanner\"]","[data-callback=\"accounts/hide-banner/CookiesBanner\"] button[class*=\"ManageLink\"]","[data-testid=\"modal-body-content\"] [class*=\"IndividualBox\"] input[type=\"checkbox\"]","[data-testid=\"modal-body-content\"] [class*=\"IndividualBox\"] input[type=\"checkbox\"][aria-disabled=\"false\"]:checked","[data-testid=\"modal-body-content\"] [class*=\"Footer\"] button",".optanon-alert-box-wrapper",".optanon-alert-box-wrapper .optanon-toggle-display","#optanon-popup-wrapper","#optanon-menu li.menu-item-on:is(.menu-item-performance,.menu-item-functional,.menu-item-advertising,.menu-item-social) button","#optanon-popup-more-info-bar .optanon-status-editable .optanon-status-on label","#optanon-popup-bottom .optanon-save-settings-button button","%2C2%3A0%2C3%3A0%2C4%3A0","[role=dialog][aria-labelledby=cookie-banner-title]","xpath///div[@role='dialog'][@aria-labelledby='cookie-banner-title']//button[normalize-space()='Manage preferences']","xpath///div[@role='dialog'][.//input[@id='consent-toggle-analytics']]//button[normalize-space()='Reject all']","#consent-toggle-analytics:not(:checked)","xpath///div[@role='dialog'][.//input[@id='consent-toggle-analytics']]//button[normalize-space()='Save preferences']","#cookie-notification #accept-cookie","#cookie-notification:not(.hide)","cookies-accepted=true","div[role=alertdialog][data-nosnippet][aria-describedby]","div[role=alertdialog][data-nosnippet][aria-describedby] > div > div:last-child > div:last-child > button","div[role=dialog][data-nosnippet][aria-labelledby] > div > div:last-of-type > div > div:nth-child(2) > button","[data-test=\"cookie-banner\"]","#CookieNotice","#CookieNotice > div[onclick]","Notice=yes","#tkConsentmanager","#tkConsentmanager .g-consentmanager__confirm-selection","tkConsentWirtschaftlicherWerbeeinsatz=0","#cookie-consent #cookie-consent-btn-customise","#cookie-consent #cookie-consent-btn-accept-some","#cookie-consent-btn-customise","#consent-marketing:checked","#consent-marketing","#cookie-consent-btn-accept-some","%22analytics%22%3Afalse%2C%22marketing%22%3Afalse","#cookie-compliant","#cookie-compliant #saveAndAcceptCookies","#cookie-compliant #cookies-config","#cookie-compliant #cookie_b:checked","#cookie-compliant #cookie_b","#cookie-compliant #cookie_c:checked","#cookie-compliant #cookie_c","ALLOW_COOKIES=a","ALLOW_COOKIES=a-","xpath///div[contains(@class, 'fixed') and contains(., 'Cookieをブロック') and .//button[normalize-space()='Cookieの設定']]","xpath///div[contains(@class, 'fixed') and contains(., 'Cookieをブロック')]//button[normalize-space()='Cookieの設定']","xpath///button[normalize-space()='設定を保存する']",".optIn",".optIn .js-optin-cookie-settings","label[for=\"TAB-02\"]","label[for=\"TAB-02\"] + .tab-content .toggleSwitch__circle","label[for=\"TAB-03\"]","label[for=\"TAB-03\"] + .tab-content .toggleSwitch__circle",".js-modal-save-settings","__performanceCookieFlag__=0","__targetingCookieFlag__=0",".banner-setting-cookie",".banner-setting-cookie.show",".banner-setting-cookie .btn-setting",".menu-setting-cookie.show","#performance_cookie_off","#social_cookie_off",".menu-setting-cookie.show .btn-confirm-selection","div[role=dialog][aria-labelledby=privacy-notice-title]","div[aria-labelledby=privacy-notice-title] button[role=switch][aria-checked=true]","div[aria-labelledby=privacy-notice-title] button[role=switch][aria-checked=false]","div[aria-labelledby=privacy-notice-title] button:not([role=switch]):last-child",".fixed.bottom-0:has([data-test=cookieBannerButton])",".fixed.bottom-0 [data-test=cookieBannerButton]","#cookie-modal-window button[name=save-cookies]","#cookie-modal-window.show button[name=save-cookies]","#cookie-modal-window #check-usability:checked","#cookie-modal-window #check-usability","#cookie-modal-window #check-statistics:checked","#cookie-modal-window #check-statistics","statistics",".cm-Cookie.js-Cookie",".cm-Cookie.js-Cookie .js-CookieBtn","[class*=\"cookie-warning-wrapper\"]","[class*=\"cookie-warning-wrapper\"] #notAllowCookiesButton","#notAllowCookiesButton","COOKIE_WARNING_REJECTED=true","#pp .cookiesnoticev2","#pp .cookiesnoticev2 #reject_all","\"analiticas\": {\"All\":false","#tse-consent","#tse-consent .tse-more","#tse-consent .tse-opts .tse-no","#tse-consent .tse-t-ga:checked","#tse-consent .tse-no","[data-ti=\"disclaimer_wrapper\"]",".tvp-cookie-overlay",".tvp-cookie-overlay .tvp-covl",".tvp-covl .tvp-covl__sb",".tvp-covl .tvp-covl__save",".tvp-covl input.iabd:not(:checked)",".tvp-covl input.iabd","TVPtcs22=","[data-a-target=\"consent-banner\"],.ReactModalPortal:has([data-a-target=consent-modal-save])","[data-a-target=\"consent-banner\"]","[data-a-target=\"consent-banner-accept\"]","[data-a-target=\"consent-banner\"] button:not([data-a-target])","button[data-a-target=\"consent-banner-manage-preferences\"]","input[type=checkbox][data-a-target=tw-checkbox]:not([disabled])","input[type=checkbox][data-a-target=tw-checkbox]:not(:checked):not([disabled])","[data-a-target=consent-modal-save]",".ReactModalPortal:has([data-a-target=consent-modal-save])","#splash .subcolumns .subcr a[href='#']","#splash .subcolumns","#splash .subcr a[href='#']","huubShowInfo=\"false\"","#footer_tc_privacy","#privacy__modal__close, #footer_tc_privacy #privacy__links__center","#privacy__modal__close, #footer_tc_privacy","#privacy__modal__close","#footer_tc_privacy #privacy__links__center","#privacy_options #options_tc_privacy_button","UBI_PRIVACY_POLICY_VIEWED=true","UBI_PRIVACY_ADS_OPTOUT=true",".cookie-alert .cookies-manager__btn-open",".cookie-alert button.cookies-manager__btn-open",".cookies-manager__window",".cookies-manager input.toggle:checked:not(:disabled)",".cookies-manager__btn-save","udgCookiesPreferences=set",".toasterAlert .toaster",".toasterAlert .toaster-content a[href*='/npp/OSPP-']",".toasterAlert .toaster-close","#langModal .lang-modal__text","#langModal .lang-modal__content > .lang-modal__close","div[role='presentation']:has(p[data-sentry-source-file='CookieBanner.tsx'])","p[data-sentry-source-file='CookieBanner.tsx']","div[role='presentation']:has(p[data-sentry-source-file='CookieBanner.tsx']) button[data-sentry-element='UCButton']:nth-of-type(2)","UCAcceptCookie=3",".js-cookie-preferences",".js-cookie-preferences .js-manage-cta",".js-cookie-preferences.is-active",".js-cookie-preferences .js-manage-panel button[type=submit]","label[for=performace-no]","label[for=targeted-advertising-no]","advertisingCookies=false","performanceAnalyticsCookies=false","#__tealiumGDPRcpPrefs #consent-container","#__tealiumGDPRcpPrefs #consent-container #consent-modal-settings","#no-consent-popup-close-modal","#cookieModal","#cookieModal [onclick*=\"cookiesPolicy.selDefAndloadScript\"]","unive.it=1","noiframe=checked","socialpix=checked","#acceptCookies","#acceptCookies button","app-cookie-consent > .cookie-banner","app-cookie-consent .cookie-banner","app-cookie-consent .cookie-banner > div > button:nth-of-type(2)","#modal-consent-banner","#modal-consent-banner #btn-edit-cookie-consent","#cookie-consent-banner #btn-edit-cookie-consent","#cookie-consent-dialog #btn-accept-some","#consent-ad:checked","#consent-ad","#cookie-consent-dialog",".ucb",".ucb-banner",".ucb-banner .ucb-btn-save","#cookie-blur","#cookie-notice #cookie_notice_manage","COOKIES_ADVERTISING=0","#js-pw-consent-wrapper bgl-modal[test-id='cookie-modal']","#js-pw-consent-wrapper [data-ta-id='pw-consent-rejectAllButton']","div.fixed:has(#modal-title) button.btn-cta","div.fixed:has(#modal-title) p button","label[for=cookies-functional]","div.fixed:has(#cookies-functional:checked) button.btn-cta","xsarusCookieSettings=disabled","app-cookiewindow","app-cookiewindow #accept-choice","app-cookiewindow input.cookie-checkbox:checked:not([disabled])","cookie-consent=%5B%5D",".alert-cookie #dismiss-cookie-banner-button","vd_cookie_warning=1",".gdpr_container",".gdpr_modal_container",".gdpr .gdpr_manage_cookies_button",".gdpr .gdpr_container",".gdpr_modal .gdpr_modal_button_reject","vg_consent={\"functionality\":false,\"performance\":false,\"targeting\":false}",".CookieBanner",".CookieBanner #Cookie_Selected",".CookieBanner:not(.out) #Cookie_Selected",".CookieBanner input[type=checkbox]:checked","CookieConsent=required","CookieConsent=required,",".bcp-contenedor-aviso.mostrar",".bcp-politica-uso-cookie-adobe .bcp-btn-configurar",".bcp-contenedor-aviso.mostrar .bcp-btn-configurar",".bcp-configuracion-politica-cookie.mostrar .bcp-guardar-preferencia","politica_privacidad_marketing_analitica=false","politica_privacidad_personalizacion=false","div.fixed.bottom-0:has(svg[data-icon=\"cookie-bite\"])","div.fixed.bottom-0:has(svg[data-icon=\"cookie-bite\"]) button",".component-lightbox-gdpr",".component-lightbox-gdpr .gdpr_cookie_settings_accept_cookies",".gdpr_cookie_settings_accept_cookies__button-container__button.button--solid--secondary",".gdpr_cookie_settings_cookie_settings",".gdpr_cookie_settings_cookie_settings .component-toggle-button[toggle_selected=True]",".gdpr_cookie_settings_cookie_settings__main-section__button-container__button","_vinnova_gdpr=0",".cookie-policy-modal",".manage-cookies-modal",".cookie-policy-modal .cookie-policy-details button.manage",".manage-cookies-modal .manage-cookies-footer button.btn-outline-primary",".dip-consent,.dip-consent-container",".dip-consent-container",".dip-consent-content",".dip-consent-btn[tabindex=\"2\"]","dialog.cm-banner","dialog.cm-banner .cm-actions","dialog.cm-banner[open]","dialog.cm-banner .cm-actions .cm-btn--outline","xpath///dialog[contains(@class,'cm-banner')]//div[contains(@class,'cm-actions')]/button[normalize-space()='Weiger alles']","cm_consent_v3=necessary|","cookie-banner#cookie-banner-host","C3%3A0","C4%3A0",".footer-signup:has(consent-scheduler > .cookie-consent-js:not(.hidden))","consent-scheduler > .cookie-consent-js",".footer-signup.active consent-scheduler > .cookie-consent-js:not(.hidden)","#band-cookies","#band-cookies-close","a[href=\"https://www.walmartcanada.ca/cookie-notice\"]","button[data-dca-intent=\"open\"][role=\"link\"]","#advertisingCookies","#personalizationCookies:checked, #advertisingCookies:checked","xpath///button[contains(., 'Save settings') or contains(., 'Enregistrer les paramètres')]","&p13n=false&ads=false&",".MuiDialog-root [role=dialog] img[src*=\"portalCKM-cookie-dialog\"]",".MuiDialog-root [role=dialog] button.MuiButton-outlined",".MuiDialog-root [role=dialog] .MuiFormGroup-root button.MuiButton-outlined",".MuiDialog-root [role=dialog] .MuiFormGroup-root input[type=checkbox]:checked:not(:disabled)",".MuiDialog-root [role=dialog]",".cookie-banner .btn-accept-selected",".cookie-banner .toggle-switch[aria-pressed='true']",".gdpr-popup",".gdpr-popup #gdpr-popup__show-preferences",".gdpr-popup.gdpr-popup--show","#gdpr-popup__show-preferences","#gdpr-popup__preferences button[data-gdpr=button][value=save]","#gdpr-popup__preferences button[data-gdpr=switch][aria-checked=true]","%22interactedWith%22:true","%22marketing%22:%22revoked%22","[role=dialog] [data-testid=view-preferences], .CookieNotice-Dialog [data-testid=Preferences]","[role=dialog] [data-testid=view-preferences]","[role=dialog] [data-testid=save-preferences]",".CookieNotice-Dialog [data-testid=Preferences]",".CookieNotice-Dialog [data-testid=UpdateAndClose]","%22analytics%22:false%2C%22marketing%22:false",".shopify-section.cookies:has(.accept-cookies)",".shopify-section.cookies .accept-cookies","#cookiePolicy:has(#cookiePolicyClose)","#cookiePolicy #cookiePolicyWrap #cookiePolicyClose","dialog[aria-labelledby=\"consent-title\"]","div.animate-slideFromLeft.fixed.bottom-0.z-50","dialog[aria-labelledby=\"consent-title\"], div.animate-slideFromLeft.fixed.bottom-0.z-50","dialog[aria-labelledby=\"consent-title\"] button.border-xe-primary-500, div.animate-slideFromLeft button.border-xe-primary-500","[data-testid=\"performance-toggle\"]","dialog[aria-labelledby=\"consent-title\"] button.bg-xe-primary-500, div.animate-slideFromLeft button.bg-xe-primary-500","xeConsentState={%22performance%22:false%2C%22marketing%22:false","[data-role=\"cookies-modal\"]","[data-role=\"cookies-modal\"] [data-opt-hydration=\"cookies-dialog-eu\"]","[data-role=\"cookies-modal\"] [class*=experimentalButtons] button:nth-of-type(2)","[data-role=\"cookies-modal\"] [class*=container]","[class*=cookiesAnnounce]","[class*=cookiesAnnounce] [class*=announceText]","form#consent-dialog button[data-testid=give-consent-button]","form#consent-dialog","form#consent-dialog button[name=read-more]","form#consent-dialog fieldset","form#consent-dialog fieldset input[type=checkbox]:checked:not([disabled])","cookies_marketing_ok=false","#cookieBar","#cookieBar .js-cookies-btn","#cookieBar [data-event=cookies-show-settings]","#cookiesPopup .js-save-settings","#cookiesPopup .js-switch.active:not(.is-required)","\"ad_storage\":\"denied\"","div.cookie.flex.flex-wrap","xpath///div[contains(@class,'cookie')]//button[normalize-space()='Deny']","#consent-page","#consent-page button[value=reject]","article:has(a[href*='shueisha.co.jp/privacy'])","article:has(a[href*='shueisha.co.jp/privacy']) > div","article:has(a[href*='shueisha.co.jp/privacy']) > div > div:last-child","#colorbox.colorbox-cookie-consent","#cboxOverlay.colorbox-cookie-consent","#cookie-consent form.cookie-consent","#colorbox input.cookie-consent-reject-all","ConsentMarketing=False",".cookies-box .cookies-btn-customize",".manage-consent-preferences-dialog, .el-dialog[aria-label='Manage Consent Preferences']",".manage-consent-preferences-dialog .van-checkbox__icon--checked, .el-dialog[aria-label='Manage Consent Preferences'] .el-checkbox.is-checked",".manage-consent-preferences-dialog .van-dialog__confirm, .el-dialog[aria-label='Manage Consent Preferences'] .el-dialog__footer button","yuntrackAccept=agree","#gdvdl-cookie-consent-dialog-content-button-auswahl-button","#gdvdl-cookie-consent-dialog-tracking-cookies-checkbox-checkbox-input:checked","#consent-init","#consent-init #consent-configure","#consent-update #consent-configuration-save","zinio-cookie-consent",".cookies.main-class .customize-btn",".cookies.main-class .cookies-container .customize-btn",".cookies.main-class .cookies-hidden .el-switch",".cookies-hidden .el-switch.is-checked:not(.is-disabled)",".cookies.main-class .cookies-hidden .accept-btn","validCookies=general--","#rgpd-banner","#rgpd-banner .gdrp-required","cookie_consent_ads=off","cookie_consent=1","zz-cookie-banner","user.consent=true","consent.analytics=false","[class*='CookieDisclaimerContainer']","[class*='CookieDisclaimerContainer'] [class*='CookieDisclaimerClose']"],"r":[[1,"123inkt",2,"",22,[0],[{"e":1}],[{"check":"any","v":2}],[{"c":1}],[],{}],[1,"1fichier",1,"",22,[3],[{"e":4}],[{"v":5}],[{"h":5}],[],{}],[1,"2gis",2,"",22,[6],[{"e":6}],[{"v":6}],[{"c":7}],[{"check":"none","timeout":1000,"wv":6}],{}],[1,"abconcerts.be",2,"",22,[8],[{"e":9}],[{"v":9}],[{"if":{"e":10},"then":[{"k":10}],"else":[{"k":11},{"c":12}]}],[],{"intermediate":false}],[1,"abebooks",2,"",22,[13],[{"e":14}],[{"v":15}],[{"c":16},{"check":"none","timeout":2000,"optional":true,"wv":15}],[{"cc":17}],{}],[1,"accept-cookie-box",1,"",22,[18],[{"e":19}],[{"v":18}],[{"h":18}],[],{}],[1,"acconsento",2,"",22,[20],[{"e":21}],[{"v":21}],[{"if":{"e":22},"then":[{"c":22}],"else":[{"c":23}]}],[{"cc":24},{"cc":25}],{}],[1,"acos-cms",2,"",22,[26],[{"e":27}],[{"v":27}],[{"c":28},{"check":"none","wv":27}],[{"cc":29}],{"intermediate":false}],[1,"acris",2,"",22,[30],[{"e":31}],[{"v":32}],[{"check":"any","wv":33},{"wait":500},{"c":33}],[],{}],[1,"adaptivemedia",2,"",22,[34],[{"e":35}],[{"v":36}],[{"c":37}],[{"cc":38}],{}],[1,"admetricspro",0,"",22,[39,40],[{"e":41}],[{"v":42}],[{"if":{"e":43},"then":[{"all":true,"optional":true,"k":44},{"c":45}],"else":[{"c":46},{"c":47}]}],[{"check":"none","timeout":3000,"wv":42}],{}],[1,"adnuntius",2,"",22,[48],[{"e":49}],[{"v":48}],[{"c":49}],[{"check":"none","v":48}],{}],[1,"adopt",2,"",22,[50],[{"e":51}],[{"v":50}],[{"c":52}],[{"eval":"EVAL_ADOPT_TEST"}],{}],[1,"Adroll",2,"",22,[53],[{"e":53}],[{"v":53}],[{"c":54}],[{"negated":true,"cc":55}],{}],[1,"adstate",2,"",22,[56],[{"exists":["adstate-settings-component app-wrapper","#cookie-pop-up-only-necessary"]}],[{"visible":["adstate-settings-component app-wrapper","app-cookie-pop-up"]}],[{"waitForThenClick":["adstate-settings-component app-wrapper","#cookie-pop-up-only-necessary"]}],[{"waitForVisible":["adstate-settings-component app-wrapper","app-cookie-pop-up"],"check":"none","timeout":2000}],{}],[1,"albelli-photobox",0,"",22,[57],[{"e":58}],[{"v":58}],[{"if":{"v":59},"then":[{"c":59}],"else":[{"if":{"v":60},"then":[{"c":60}],"else":[{"c":61}]},{"wv":62},{"all":true,"optional":true,"k":63},{"c":62}]}],[{"any":[{"cc":64},{"cc":65}]}],{}],[1,"alertamodal-cookies",2,"",22,[66],[{"e":67}],[{"v":67}],[{"c":67}],[{"cc":68}],{}],[1,"alertnotification-alert-bar",1,"",22,[69],[{"e":69}],[{"v":69}],[{"h":69}],[],{}],[1,"altamar-cookieconsent",2,"",22,[],[{"e":70}],[{"v":70}],[{"c":70},{"wv":71},{"if":{"e":72},"then":[{"k":73}]},{"c":74}],[{"cc":75}],{}],[1,"amasty-gdpr",0,"",22,[],[{"e":76}],[{"v":76}],[{"timeout":10000,"w":77},{"if":{"v":78},"then":[{"c":79}],"else":[{"k":80},{"wv":81},{"all":true,"optional":true,"k":82},{"retry":3,"retryInterval":500,"c":83}]}],[{"check":"none","timeout":5000,"wv":76}],{}],[1,"amasty-gdpr-hyva",0,"",22,[],[{"e":84}],[{"v":85},{"negated":true,"e":86}],[{"check":"none","timeout":5000,"wv":87},{"if":{"e":88},"then":[{"c":88},{"check":"none","timeout":3000,"optional":true,"wv":85},{"if":{"v":85},"then":[{"k":88}]}],"else":[{"c":89},{"timeout":2000,"optional":true,"wv":87},{"if":{"v":87},"then":[],"else":[{"k":89}]},{"wv":87},{"timeout":5000,"wv":90},{"all":true,"optional":true,"k":91},{"c":87},{"check":"none","timeout":10000,"optional":true,"wv":87},{"check":"none","timeout":1000,"optional":true,"wv":85},{"if":{"v":85},"then":[{"optional":true,"k":92}]}]}],[{"any":[{"e":86},{"check":"none","timeout":5000,"wv":85}]}],{}],[1,"amasty-gdpr-sidebar",0,"",22,[],[{"e":93},{"negated":true,"e":76}],[{"v":94}],[{"if":{"v":95},"then":[{"timeout":10000,"retry":5,"retryInterval":1000,"c":96}],"else":[{"all":true,"optional":true,"k":97},{"timeout":10000,"retry":5,"retryInterval":1000,"c":98}]}],[{"check":"none","timeout":5000,"wv":94}],{}],[1,"amazon-hiring",2,"",22,[],[{"e":99}],[{"v":99}],[{"k":100},{"check":"none","timeout":2000,"wv":99},{"if":{"e":101},"then":[{"k":101}]},{"check":"none","timeout":2000,"wv":102}],[],{}],[1,"amazon.com",2,"",22,[103],[{"e":103}],[{"check":"any","v":104}],[{"wv":105},{"wait":5000},{"k":105}],[],{}],[1,"amex",0,"",22,[106],[{"e":106}],[{"v":106}],[{"c":107}],[],{}],[1,"ancestry",2,"",22,[108,109],[{"e":110}],[{"v":110}],[{"retry":3,"c":110}],[{"timeout":1000,"check":"none","wv":110}],{}],[1,"anthropic",2,"",22,[],[{"e":111}],[{"v":111}],[{"c":112}],[{"cc":113}],{}],[1,"AppConsent",2,"",22,[114],[{"e":115}],[{"v":114}],[{"waitFor":["iframe[srcdoc*='cdn.appconsent.io/tcf2-clear/']",".button__refuseAll, .button__skip"]},{"if":{"exists":["iframe[srcdoc*='cdn.appconsent.io/tcf2-clear/']",".button__refuseAll"]},"then":[{"click":["iframe[srcdoc*='cdn.appconsent.io/tcf2-clear/']",".button__refuseAll"]}],"else":[{"click":["iframe[srcdoc*='cdn.appconsent.io/tcf2-clear/']",".button__skip"]}]}],[{"timeout":1000,"check":"none","wv":114}],{}],[1,"AppConsent legacy",2,"",22,[116],[{"e":117}],[{"v":116}],[{"waitFor":["iframe[srcdoc*='frame-root']",".button__skip, .button__openPrivacyCenter"]},{"if":{"exists":["iframe[srcdoc*='frame-root']",".button__skip"]},"then":[{"click":["iframe[srcdoc*='frame-root']",".button__skip"]}],"else":[{"click":["iframe[srcdoc*='frame-root']",".button__openPrivacyCenter"]},{"waitForThenClick":["iframe[srcdoc*='frame-root']",".button__refuseAll"]},{"waitForThenClick":["iframe[srcdoc*='frame-root']",".button__save"]}]}],[{"timeout":1000,"check":"none","wv":116}],{}],[1,"aquasana.com",2,"",22,[118],[{"v":118}],[{"v":118}],[{"if":{"e":119},"then":[{"k":119}],"else":[{"h":118}]}],[],{}],[1,"arbeitsagentur",2,"",22,[120],[{"e":121}],[{"e":122}],[{"waitForThenClick":["bahf-cookie-disclaimer-dpl3","#bahf-cookie-disclaimer-modal .ba-btn-contrast"]}],[{"cc":123}],{}],[1,"arto",0,"",22,[124],[{"e":125}],[{"v":126}],[{"c":126}],[{"cc":127}],{}],[1,"as-adventure",2,"",22,[128,129,130],[{"e":131}],[{"check":"any","v":132}],[{"all":true,"retry":10,"retryInterval":500,"c":131}],[{"timeout":2000,"check":"none","wv":132}],{}],[1,"asahi-interactive",2,"",22,[133],[{"e":134}],[{"v":133}],[{"c":135}],[{"cc":136}],{}],[1,"askas",2,"",22,[137],[{"e":137},{"e":138},{"e":139}],[{"v":137}],[{"if":{"e":140},"then":[{"if":{"check":"none","v":140},"then":[{"k":141},{"timeout":2000,"optional":true,"wv":140}]},{"k":140}],"else":[{"if":{"check":"none","v":139},"then":[{"k":141},{"timeout":2000,"wv":139}]},{"all":true,"optional":true,"k":142},{"k":139}]}],[{"cc":143},{"cc":144}],{}],[1,"aspnet-cookieinfo",0,"",22,[145],[{"e":146}],[{"v":145}],[{"c":146}],[{"cc":147}],{}],[1,"astro-cookie-notice-fzbxxtek",1,"",22,[148],[{"e":149}],[{"v":148}],[{"h":148}],[],{}],[1,"asus",2,"",22,[150],[{"e":151}],[{"v":151}],[{"if":{"e":152},"then":[{"k":152}],"else":[{"c":153},{"c":154}]}],[],{}],[1,"atcom-cookiemon",2,"",22,[155],[{"e":156}],[{"v":157}],[{"c":156}],[{"timeout":1000,"check":"none","wv":157},{"cc":158}],{}],[1,"atomstore",0,"",10,[159,160],[{"e":161}],[{"check":"any","v":162}],[{"if":{"e":163},"then":[{"c":164}],"else":[{"if":{"e":165},"then":[{"c":166}],"else":[{"c":167}]}]},{"check":"none","wv":162}],[{"cc":168}],{}],[1,"atruvia-consent-layer",2,"",22,[169],[{"e":170}],[{"v":171}],[{"c":172}],[{"timeout":2000,"check":"none","wv":171}],{}],[1,"autodoc",2,"",22,[173],[{"e":174}],[{"v":174}],[{"c":174}],[{"wait":2000},{"cc":175}],{}],[1,"automattic-cmp-optout",2,"",22,[176],[{"e":176}],[{"v":176}],[{"k":177},{"all":true,"c":178},{"k":179}],[],{}],[1,"autoscout24",2,"",22,[180],[{"e":181}],[{"v":181}],[{"c":182},{"timeout":1000,"optional":true,"c":182}],[{"wait":500},{"cc":183}],{}],[1,"avacy",2,"",22,[184,185],[{"e":186}],[{"check":"any","v":186}],[{"if":{"check":"any","v":187},"then":[{"c":187}],"else":[{"if":{"check":"any","v":188},"then":[{"k":188}],"else":[{"if":{"e":189},"then":[{"c":189}],"else":[{"c":190},{"wv":191},{"if":{"v":192},"then":[{"k":192}]},{"k":191}]}]}]}],[],{}],[1,"avada-cookie-consent",2,"",22,[193],[{"e":194}],[{"check":"any","v":194}],[{"c":194},{"any":[{"check":"none","timeout":1000,"wv":193},{"c":195}]}],[{"cc":196}],{}],[1,"avada-privacy-bar",2,"",22,[197],[{"e":198}],[{"check":"any","v":197}],[{"if":{"e":199},"then":[{"all":true,"k":199}],"else":[{"all":true,"optional":true,"k":200},{"all":true,"k":201}]}],[{"check":"none","timeout":1000,"wv":197}],{}],[1,"avada-privacy-bar-cosmetic",1,"",22,[197],[{"e":201}],[{"check":"any","v":197}],[{"h":197}],[],{}],[1,"avg-cookiebanner",2,"",22,[202],[{"e":202}],[{"negated":true,"cc":203},{"v":204}],[{"if":{"e":205},"then":[{"c":205}],"else":[{"all":true,"optional":true,"k":206},{"if":{"e":207},"then":[{"retry":3,"c":207}],"else":[{"retry":3,"c":208}]}]}],[{"cc":203}],{}],[1,"avvio",2,"",22,[209],[{"e":210}],[{"check":"any","v":211}],[{"if":{"v":212},"then":[{"c":213}]},{"wv":214},{"if":{"e":215},"then":[{"all":true,"k":216}]},{"k":214},{"check":"none","wv":209}],[{"cc":217}],{}],[1,"aws.amazon.com",2,"",22,[218,219,220,221],[{"e":218}],[{"v":218}],[{"if":{"e":222},"then":[{"k":222}],"else":[{"k":223},{"w":224},{"all":true,"optional":true,"k":225},{"k":226}]}],[],{}],[1,"axeptio",2,"",22,[227],[{"e":227}],[{"any":[{"e":228},{"v":229},{"visible":[".axeptio_mount .needsclick",".axeptio_widget"]},{"cc":230}]}],[{"if":{"e":231},"then":[{"waitForVisible":[".axeptio_mount .needsclick","button#axeptio_btn_dismiss,button.ax-discardButton,.ax-widget-relifted [data-testid=widget-header] > button,button#axeptio_btn_close"]},{"wait":300},{"if":{"exists":[".axeptio_mount .needsclick","button#axeptio_btn_dismiss,button.ax-discardButton,.ax-widget-relifted [data-testid=widget-header] > button"]},"then":[{"click":[".axeptio_mount .needsclick","button#axeptio_btn_dismiss,button.ax-discardButton,.ax-widget-relifted [data-testid=widget-header] > button"]}],"else":[{"click":[".axeptio_mount .needsclick","button#axeptio_btn_close"]}]}],"else":[{"wv":232},{"wait":300},{"if":{"e":233},"then":[{"k":233}],"else":[{"k":234}]}]}],[{"cc":235}],{}],[1,"axeptio-tcf",2,"",22,[236],[{"any":[{"e":237},{"exists":["body > [style*='--ax-primary-color']","[id^='axeptio_btn_']"]}]}],[{"visible":["body > [style*='--ax-primary-color']",".modal.show"]}],[{"waitForVisible":["body > [style*='--ax-primary-color']","#axeptio_btn_dismiss, .modal-continue a"]},{"if":{"exists":["body > [style*='--ax-primary-color']","#axeptio_btn_dismiss"]},"then":[{"click":["body > [style*='--ax-primary-color']","#axeptio_btn_dismiss"]}],"else":[{"click":["body > [style*='--ax-primary-color']",".modal-continue a"]}]}],[],{}],[1,"aylo-cookie-banner",2,"",22,[238],[{"e":239},{"e":240}],[{"v":239},{"any":[{"v":241},{"eval":"EVAL_AYLO_COOKIE_MANAGER_READY"}]}],[{"if":{"v":242},"then":[{"c":242}],"else":[{"if":{"v":243},"then":[{"wait":8000},{"c":243}],"else":[{"c":244}]}]},{"optional":true,"c":245}],[{"any":[{"cc":246},{"cc":247}]}],{}],[1,"b-cookie",1,"",22,[248],[{"e":248}],[{"v":248}],[{"h":248}],[],{}],[1,"baden-wuerttemberg.de",2,"",22,[249],[{"e":249}],[{"v":249}],[{"if":{"e":250},"then":[{"k":250}],"else":[{"all":true,"optional":true,"k":251},{"k":252}]}],[],{}],[1,"bancaditalia",2,"",22,[253],[{"e":254}],[{"v":253}],[{"c":254}],[{"cc":255}],{}],[1,"bannercookie-dashboard",2,"",22,[256],[{"e":257}],[{"v":257}],[{"c":257}],[{"cc":258}],{}],[1,"bathnes-cookie-banner",2,"",22,[259],[{"e":259}],[{"v":260}],[{"c":260}],[{"check":"none","timeout":1000,"wv":259}],{}],[1,"bayern-stmas",2,"",22,[261],[{"e":262}],[{"v":262}],[{"if":{"e":263},"then":[{"k":264}]},{"retry":3,"retryInterval":500,"c":262},{"check":"none","timeout":2000,"optional":true,"wv":261}],[{"check":"none","timeout":2000,"wv":261}],{}],[1,"bbb.org",0,"",22,[265],[{"e":266}],[{"v":267}],[{"wv":268},{"wait":500},{"k":268},{"w":269},{"all":true,"optional":true,"k":270},{"k":271},{"c":272}],[],{}],[1,"bbva",2,"",22,[273],[{"e":274}],[{"v":274}],[{"c":274},{"check":"none","wv":275}],[{"cc":276}],{}],[1,"bdirect-booking-engine",2,"",22,[277],[{"e":278}],[{"v":278}],[{"retry":2,"c":279}],[{"cc":280}],{"intermediate":false}],[1,"beetle-tracking",2,"",22,[281],[{"exists":["beetle-tracking-consent-modal",".consent"]}],[{"visible":["beetle-tracking-consent-modal",".consent__dialog-wrapper"]}],[{"waitForThenClick":["beetle-tracking-consent-modal",".consent__button-decline-all"],"retry":10,"retryInterval":500}],[{"cc":282}],{}],[1,"belarus-cookie-info",2,"",10,[283],[{"e":284}],[{"v":284}],[{"c":284}],[{"cc":285}],{}],[1,"betheme",2,"",22,[286],[{"e":287}],[{"v":288}],[{"c":287}],[{"cc":289}],{}],[1,"betterhelp",0,"",22,[290,291],[{"any":[{"e":292},{"e":293}]}],[{"any":[{"check":"any","v":292},{"check":"any","v":293}]}],[{"if":{"check":"any","v":294},"then":[{"k":294}],"else":[{"if":{"check":"any","v":292},"then":[{"k":292},{"timeout":2000,"optional":true,"check":"any","wv":293},{"if":{"check":"none","v":293},"then":[{"k":292}]}]},{"check":"any","wv":293},{"all":true,"optional":true,"k":295},{"k":293}]}],[{"cc":296},{"cc":297}],{}],[1,"bigcommerce-consent-manager",0,"",22,[298],[{"v":298},{"eval":"EVAL_BIGCOMMERCE_CONSENT_MANAGER_DETECT"}],[{"check":"any","v":299}],[{"c":300}],[{"cc":301}],{}],[1,"bigcrunch",2,"",10,[302,303],[{"exists":["#bc-cmp-host, #bc-cmp-host-auto","#bc-cmp-banner"]}],[{"visible":["#bc-cmp-host, #bc-cmp-host-auto","#bc-cmp-banner-container:not([style*=\"display: none\"]) #bc-cmp-banner"]}],[{"waitForThenClick":["#bc-cmp-host, #bc-cmp-host-auto","#bc-cmp-banner [data-action=reject-all]"]}],[{"waitForVisible":["#bc-cmp-host, #bc-cmp-host-auto","#bc-cmp-banner-container:not([style*=\"display: none\"]) #bc-cmp-banner"],"timeout":2000,"check":"none"}],{}],[1,"bigid",2,"",22,[304],[{"e":304}],[{"visible":["#bigidcmp-banner-widget","#cmp-accept-all"]}],[{"if":{"exists":["#bigidcmp-banner-widget","#cmp-reject-all"]},"then":[{"waitForThenClick":["#bigidcmp-banner-widget","#cmp-reject-all"]}],"else":[{"if":{"exists":["#bigidcmp-banner-widget","#cmp-custom-permissions"]},"then":[{"waitForThenClick":["#bigidcmp-banner-widget","#cmp-custom-permissions"]},{"waitForVisible":["#bigidcmp-banner-widget","#cmp-submit"]},{"click":["#bigidcmp-banner-widget","button[role=\"switch\"]:not([disabled]) > span[class*=\"translate-x-[1.1rem]\"]"],"all":true,"optional":true},{"waitForThenClick":["#bigidcmp-banner-widget","#cmp-submit"]}],"else":[{"waitForThenClick":["#bigidcmp-banner-widget","div[tabindex=\"0\"]:has(> svg #times-solid)"]}]}]}],[{"cc":305},{"cc":306}],{}],[1,"bing.com",2,"",22,[307],[{"e":308}],[{"v":308},{"v":309}],[{"wait":500},{"c":310}],[{"cc":311}],{}],[1,"binogi",2,"",22,[312],[{"e":313}],[{"v":312}],[{"retry":3,"c":313}],[{"check":"none","v":312}],{}],[1,"bleau-cookiecontrol",2,"",22,[314],[{"e":315}],[{"v":316}],[{"c":315}],[{"check":"none","wv":314},{"cc":158}],{}],[1,"blocksy",0,"",10,[317],[{"e":318}],[{"v":317}],[{"c":319}],[{"cc":320}],{"intermediate":false}],[1,"blogger-cookie-notice",2,"",22,[321],[{"e":322}],[{"v":321}],[{"c":323}],[{"cc":324}],{}],[1,"bluepark",2,"",22,[325],[{"e":326}],[{"v":327}],[{"c":327}],[{"check":"none","timeout":3000,"wv":328}],{}],[1,"bnes-cc",2,"",22,[329],[{"e":330}],[{"v":331}],[{"if":{"e":332},"then":[{"c":332}],"else":[{"c":330},{"wv":333},{"if":{"e":334},"then":[{"k":335}]},{"if":{"e":336},"then":[{"k":337}]},{"k":333}]}],[{"cc":338},{"negated":true,"cc":339}],{}],[1,"bold-cookie-consent",0,"",22,[340,341],[{"e":342}],[{"if":{"v":341},"then":[{"v":341}],"else":[{"v":340},{"check":"any","v":343}]}],[{"if":{"v":341},"then":[{"k":344},{"check":"none","timeout":3000,"optional":true,"wv":341}],"else":[{"if":{"check":"any","v":345},"then":[{"k":345}],"else":[{"k":346},{"wv":342},{"all":true,"optional":true,"k":347},{"k":348}]},{"check":"none","timeout":3000,"optional":true,"wv":340}]}],[{"if":{"e":341},"then":[{"check":"none","v":341}],"else":[{"check":"none","v":340}]}],{}],[1,"booknet",1,"",22,[349],[{"e":350}],[{"v":349}],[{"h":349}],[],{}],[1,"borlabs",2,"",22,[351],[{"e":352}],[{"v":353}],[{"timeout":3000,"optional":true,"w":354},{"if":{"e":355},"then":[{"k":355}],"else":[{"if":{"e":356},"then":[{"k":356}],"else":[{"if":{"e":357},"then":[{"k":357}],"else":[{"if":{"e":358},"then":[{"k":358},{"wv":359},{"all":true,"optional":true,"k":360},{"k":361},{"wait":500}]}]}]}]}],[{"eval":"EVAL_BORLABS_0"}],{}],[1,"bosch-dock-privacy-settings",2,"",22,[362],[{"e":362}],[{"visible":["dock-privacy-settings","#decline-all-modal-dialog button"]}],[{"waitForThenClick":["dock-privacy-settings","#decline-all-modal-dialog button"]}],[{"waitForVisible":["dock-privacy-settings","#decline-all-modal-dialog button"],"timeout":1000,"check":"none"}],{}],[1,"botble-cookie-consent",2,"",22,[363],[{"e":364}],[{"v":365}],[{"retry":5,"retryInterval":500,"c":365}],[{"check":"none","v":365}],{}],[1,"bouvet-cookiepanel",2,"",22,[366],[{"e":366}],[{"v":366}],[{"c":367}],[{"cc":368}],{}],[1,"boxprivacy",2,"",22,[369],[{"e":370}],[{"v":369}],[{"c":370}],[{"check":"none","timeout":1000,"wv":369}],{}],[1,"brainsum-cookieconsent",2,"",22,[371],[{"e":372}],[{"v":373}],[{"if":{"v":374},"then":[{"k":374}],"else":[{"k":375},{"wv":376},{"all":true,"optional":true,"k":377},{"all":true,"optional":true,"k":378},{"k":376}]}],[{"check":"none","wv":373},{"cc":158}],{}],[1,"bsgdprcookies",2,"",22,[379],[{"e":380}],[{"v":381}],[{"c":380},{"wv":382},{"all":true,"optional":true,"k":383},{"k":381},{"check":"none","timeout":2000,"optional":true,"wv":379}],[{"cc":384}],{}],[1,"bswhealth",0,"",22,[385],[{"e":385}],[{"v":386}],[{"c":387},{"wv":388},{"all":true,"optional":true,"c":389},{"c":386}],[{"cc":390}],{}],[1,"bullionbypost",2,"",22,[],[{"e":391},{"e":392}],[{"v":391}],[{"if":{"e":393},"then":[{"k":394}]},{"c":395},{"if":{"e":396},"then":[{"wait":1000},{"k":395}]},{"if":{"e":396},"then":[{"wait":1000},{"k":395}]},{"if":{"e":396},"then":[{"wait":1000},{"k":395}]},{"if":{"e":396},"then":[{"wait":1000},{"k":395}]},{"if":{"e":396},"then":[{"wait":1000},{"k":395}]}],[{"cc":397},{"cc":398}],{}],[1,"bundesarchiv-cookiebanner",2,"",22,[399,400],[{"e":401}],[{"v":401}],[{"if":{"e":402},"then":[{"all":true,"k":403}]},{"c":401}],[{"timeout":2000,"check":"none","wv":401}],{}],[1,"bundesregierung.de",2,"",22,[404],[{"e":404}],[{"v":405}],[{"wait":500},{"c":406}],[{"cc":407}],{}],[2,"burpee.com",2,"",22,[408,409],[{"e":409},{"negated":true,"e":410},{"any":[{"v":409},{"negated":true,"cc":411}]}],[{"v":412}],[{"if":{"e":413},"then":[{"c":413}],"else":[{"if":{"e":414},"then":[{"c":414}],"else":[{"if":{"e":415},"then":[{"c":415},{"all":true,"k":416},{"k":417}],"else":[{"h":418},{"removeClass":"cookie-notification-active","selector":"body","optional":true}]}]}]}],[],{}],[1,"bwr-cookie",2,"",22,[419],[{"e":420}],[{"v":421}],[{"all":true,"optional":true,"k":422},{"c":420},{"check":"none","timeout":2000,"optional":true,"wv":419}],[{"cc":423}],{}],[1,"bynder",2,"",22,[424],[{"e":425}],[{"v":425}],[{"c":425}],[{"cc":426},{"cc":427}],{}],[1,"bzga-matomo",2,"",22,[428],[{"e":429}],[{"v":429}],[{"c":429}],[{"timeout":2000,"check":"none","wv":429}],{}],[1,"c-banner-allow-cookies",0,"",10,[430],[{"e":431}],[{"v":430}],[{"c":431},{"check":"none","wv":430}],[{"cc":432}],{}],[1,"c-cookie-message",1,"",22,[433],[{"e":434}],[{"v":434}],[{"h":433}],[],{}],[1,"c-cookies-submit",1,"",22,[435],[{"e":436}],[{"v":435}],[{"h":435}],[],{}],[1,"c15t",0,"",22,[437],[{"e":438}],[{"v":438}],[{"if":{"e":439},"then":[{"k":439}],"else":[{"k":440},{"timeout":2000,"wv":441},{"all":true,"optional":true,"k":442},{"k":441}]}],[{"any":[{"cc":443},{"cc":444}]},{"negated":true,"cc":445},{"negated":true,"cc":446}],{}],[1,"carlsberg-group",2,"",22,[447],[{"e":447}],[{"v":448}],[{"c":448}],[{"cc":449}],{}],[1,"casasrurales",0,"",22,[450],[{"e":451}],[{"v":452}],[{"c":451},{"c":453},{"check":"none","timeout":3000,"optional":true,"wv":450}],[{"cc":454}],{}],[1,"casino-guru",1,"",22,[455],[{"e":456}],[{"v":457}],[{"h":455}],[],{}],[1,"cassie",0,"",10,[458],[{"e":459}],[{"v":460}],[{"c":461}],[],{}],[1,"cc_banner",1,"",22,[462],[{"e":462}],[{"v":463}],[{"h":462}],[],{}],[1,"cc-banner-springer",2,"",22,[464],[{"e":464}],[{"v":464}],[{"if":{"e":465},"then":[{"k":465}],"else":[{"c":466},{"w":467},{"all":true,"optional":true,"k":468},{"if":{"e":469},"then":[{"k":469}],"else":[{"k":470}]}]}],[{"eval":"EVAL_CC_BANNER2_0"}],{}],[1,"ccconsent-holder",2,"",22,[471],[{"e":472}],[{"v":473}],[{"if":{"v":474},"then":[{"k":474}],"else":[{"c":475}]},{"wv":476},{"all":true,"optional":true,"k":477},{"k":476}],[{"wait":1000},{"cc":478}],{}],[1,"ccm19",2,"",22,[479],[{"any":[{"e":480},{"e":481}]}],[{"v":479}],[{"if":{"e":482},"then":[{"c":482}],"else":[{"c":483},{"c":484}]}],[{"timeout":2000,"check":"none","wv":479}],{}],[1,"ccoo",2,"",22,[485],[{"e":486}],[{"v":487}],[{"c":488},{"wv":489},{"all":true,"optional":true,"k":490},{"c":486}],[{"cc":491}],{}],[1,"ceneo",2,"",22,[492],[{"e":493}],[{"v":493}],[{"c":493}],[{"timeout":1000,"check":"none","wv":492}],{}],[1,"cerezgo",2,"",22,[494,495],[{"any":[{"e":496},{"exists":["cerezgo-app","dialog.cerezgo-consent-dialog"]}]}],[{"any":[{"v":496},{"visible":["cerezgo-app","dialog.cerezgo-consent-dialog"]}]}],[{"if":{"exists":["cerezgo-app","dialog.cerezgo-consent-dialog"]},"then":[{"waitForThenClick":["cerezgo-app","dialog.cerezgo-consent-dialog button[value=reject], dialog.cerezgo-consent-dialog .cerezgo-reject-consent-trigger, dialog.cerezgo-consent-dialog .nesil-link-reject"]}],"else":[{"c":497}]}],[{"waitForVisible":[".nesil-component-banner .nesil-banner"],"check":"none","timeout":2000},{"waitForVisible":["cerezgo-app","dialog.cerezgo-consent-dialog"],"check":"none","timeout":2000}],{}],[1,"cf-gdpr-cookie-consent",2,"",22,[498],[{"e":499}],[{"v":499}],[{"c":499},{"wv":500},{"if":{"e":501},"then":[{"all":true,"k":501}]},{"k":500},{"check":"none","wv":498}],[{"cc":502},{"cc":503},{"cc":504}],{}],[1,"check24",2,"",22,[505],[{"e":506}],[{"v":507}],[{"c":506}],[{"check":"none","v":505}],{}],[1,"check24-partnerprogramm-de",2,"",22,[508],[{"e":509}],[{"check":"any","v":509}],[{"c":510}],[],{}],[1,"chefcookie",2,"",22,[511],[{"e":512}],[{"v":513}],[{"c":514}],[{"cc":515}],{}],[1,"ciaopeople.it",2,"",22,[516],[{"e":517}],[{"v":518}],[{"c":519}],[{"check":"none","timeout":5000,"wv":518}],{}],[1,"cinemaplus",2,"",22,[520],[{"e":521}],[{"v":521}],[{"c":521}],[{"check":"none","v":521}],{}],[1,"civic-cookie-control",2,"",22,[522],[{"e":523}],[{"v":524},{"v":523}],[{"if":{"v":525},"then":[{"c":525}],"else":[{"if":{"e":526},"then":[{"c":526},{"wv":527}]},{"if":{"v":525},"then":[{"c":525}],"else":[{"if":{"e":528},"then":[{"c":528}],"else":[{"c":529}]}]}]}],[],{}],[1,"ckies",2,"",22,[530],[{"e":531}],[{"v":530}],[{"c":531}],[{"cc":532}],{}],[1,"cksmodal",2,"",22,[533],[{"e":534}],[{"v":535}],[{"c":536},{"check":"none","wv":533}],[{"cc":537}],{}],[1,"click.io",2,"",22,[538],[{"e":538}],[{"v":538}],[{"w":539},{"wait":500},{"k":539},{"w":540},{"all":true,"k":540},{"k":541}],[{"cc":542}],{}],[1,"clinch",2,"",10,[543],[{"e":543}],[{"v":543}],[{"if":{"e":544},"then":[{"k":544}],"else":[{"k":545},{"all":true,"optional":true,"k":546},{"k":547}]}],[{"cc":548}],{"intermediate":false}],[1,"close-cookie-notice-snippet",1,"",22,[549],[{"e":550}],[{"v":549}],[{"h":549}],[],{}],[1,"cloudcms-cookie-alert",2,"",22,[551],[{"e":552}],[{"v":553}],[{"c":554},{"all":true,"optional":true,"k":555},{"c":556}],[{"cc":557}],{}],[1,"cloudcms-cookie-alert-notice",1,"",22,[551],[{"e":558},{"negated":true,"e":556}],[{"v":553}],[{"h":551}],[],{}],[1,"cloudflare-zaraz",2,"",22,[559],[{"exists":[".cf_modal_container",".cf_consent-buttons"]}],[{"visible":[".cf_modal_container",".cf_consent-buttons"]}],[{"waitForThenClick":[".cf_modal_container",".cf_consent-buttons #cf_consent-buttons__reject-all"]}],[],{}],[1,"cm-cookie-manager",2,"",22,[560,561],[{"e":562},{"e":563}],[{"v":563}],[{"if":{"v":564},"then":[{"k":564}]},{"wv":562},{"if":{"e":565},"then":[{"all":true,"k":565}]},{"k":562}],[{"check":"none","v":563}],{}],[1,"cmsbox",2,"",22,[],[{"e":566}],[{"v":566}],[{"c":566}],[{"timeout":2000,"check":"none","wv":567}],{}],[1,"codalt-cookie-consent",2,"",22,[568],[{"e":569}],[{"v":570}],[{"c":571}],[],{}],[1,"code3-cookies-consent",2,"",22,[572],[{"e":572},{"e":573}],[{"v":572}],[{"if":{"v":574},"then":[{"k":574}],"else":[{"k":575}]}],[{"cc":576},{"cc":577}],{}],[1,"coki61",2,"",22,[],[{"e":578}],[{"v":579}],[{"c":578}],[{"cc":580}],{}],[1,"columbia-privacy-notice",1,"",22,[581],[{"e":582}],[{"v":581}],[{"h":581}],[{"check":"none","v":581}],{}],[1,"com-consent-layer",2,"",22,[583],[{"exists":["com-consent-layer","dialog"]}],[{"visible":["com-consent-layer","dialog[open]"]}],[{"waitForThenClick":["com-consent-layer","#cmpDenyAll"]}],[{"waitForVisible":["com-consent-layer","dialog[open]"],"timeout":1000,"check":"none"}],{}],[1,"Complianz banner",2,"",22,[584],[{"e":585}],[{"check":"any","v":585}],[{"c":586}],[{"cc":587}],{}],[1,"Complianz categories",2,"",22,[588],[{"e":588}],[{"v":588}],[{"if":{"e":589},"then":[{"k":590}],"else":[{"all":true,"optional":true,"k":591},{"k":592}]}],[],{}],[1,"Complianz notice",1,"",22,[593],[{"e":594}],[{"check":"any","v":595}],[{"if":{"e":596},"then":[{"k":596}],"else":[{"h":597},{"optional":true,"h":598}]}],[],{}],[1,"Complianz opt-out",2,"",22,[599],[{"e":599}],[{"v":599}],[{"timeout":2000,"optional":true,"w":600},{"if":{"e":596},"then":[{"k":596}],"else":[{"if":{"e":601},"then":[{"k":601},{"wv":602},{"optional":true,"k":603},{"k":602}]}]}],[],{}],[1,"Complianz optin",2,"",22,[604],[{"e":604}],[{"v":605}],[{"if":{"v":596},"then":[{"k":596}],"else":[{"if":{"v":606},"then":[{"c":606},{"wv":607},{"all":true,"optional":true,"k":608},{"k":609}],"else":[{"if":{"e":590},"then":[{"k":590}],"else":[{"k":601},{"c":603},{"c":602}]}]}]},{"optional":true,"h":610}],[],{}],[1,"compricer",2,"",22,[611,612],[{"e":613},{"e":614}],[{"v":615}],[{"c":615},{"wv":613},{"all":true,"optional":true,"k":616},{"k":613},{"check":"none","optional":true,"wv":613}],[{"check":"none","timeout":2000,"wv":615},{"negated":true,"e":616}],{}],[1,"comundus-cookie-banner",2,"",22,[617],[{"e":618}],[{"v":617}],[{"if":{"v":619},"then":[{"k":619},{"timeout":2000,"wv":620}]},{"all":true,"optional":true,"k":621},{"c":620}],[],{}],[1,"concept3d",2,"",22,[622],[{"e":623}],[{"v":623}],[{"c":623},{"wv":624},{"all":true,"optional":true,"k":625},{"c":624}],[{"cc":626}],{}],[1,"conextra",2,"",22,[627,628],[{"e":629}],[{"v":629}],[{"if":{"e":630},"then":[{"c":630}],"else":[{"all":true,"optional":true,"k":631},{"c":632}]}],[{"timeout":1000,"check":"none","wv":629}],{}],[1,"consent-backdrop",2,"",22,[633],[{"e":634}],[{"v":633}],[{"all":true,"optional":true,"k":635},{"c":636}],[{"cc":637}],{}],[1,"consent-flo",2,"",22,[638],[{"e":639}],[{"v":640}],[{"if":{"e":641},"then":[{"c":641}],"else":[{"c":642},{"wv":643},{"all":true,"optional":true,"k":644},{"c":643}]}],[{"e":645}],{}],[1,"consent-studio",0,"",10,[646,647],[{"e":648}],[{"v":648}],[{"if":{"v":649},"then":[{"k":649}],"else":[{"if":{"check":"any","v":650},"then":[{"k":650}],"else":[{"if":{"e":651},"then":[{"all":true,"k":651}]},{"c":652}]}]},{"check":"none","wv":648}],[{"wait":500},{"cc":653}],{}],[1,"consentaur",2,"",22,[654],[{"e":654}],[{"v":655}],[{"c":655}],[{"cc":656}],{}],[1,"consentmagic",0,"",10,[],[{"v":657}],[{"v":657}],[{"if":{"e":658},"then":[{"retry":5,"retryInterval":500,"c":658}],"else":[{"c":659},{"wv":660},{"all":true,"optional":true,"k":661},{"c":660}]}],[{"cc":662}],{}],[1,"consentmanager-ncmp",2,"",22,[663],[{"e":664}],[{"check":"any","v":664}],[{"wait":500},{"eval":"EVAL_CONSENTMANAGER_NCMP_REJECT"}],[{"cc":665}],{}],[1,"consentmo",2,"",22,[666],[{"exists":["csm-cookie-consent",".csm-wrapper"]}],[{"visible":["csm-cookie-consent",".csm-wrapper button"]}],[{"if":{"exists":["csm-cookie-consent",".csm-wrapper .cc-deny, .csm-wrapper [data-csm-button-type='reject']"]},"then":[{"waitForThenClick":["csm-cookie-consent",".csm-wrapper .cc-deny, .csm-wrapper [data-csm-button-type='reject']"]}],"else":[{"if":{"exists":["csm-cookie-consent",".csm-wrapper [data-csm-button-type='do_not_sell']"]},"then":[{"waitForThenClick":["csm-cookie-consent",".csm-wrapper [data-csm-button-type='do_not_sell']"]},{"waitForThenClick":["csm-cookie-consent",".csm-wrapper [data-csm-button-type='dismiss']"],"timeout":2000,"optional":true}],"else":[{"waitForThenClick":["csm-cookie-consent",".csm-wrapper .cc-settings, .csm-wrapper [data-csm-button-type='preferences']"]},{"waitForVisible":["csm-cookie-consent",".csm-wrapper .cc-deny, .csm-wrapper [data-csm-button-type='accept_selected'], .csm-wrapper [data-preferences-csm-button-type='accept_selected']"]},{"if":{"exists":["csm-cookie-consent",".csm-wrapper .cc-deny"]},"then":[{"click":["csm-cookie-consent",".csm-wrapper .cc-deny"]}],"else":[{"click":["csm-cookie-consent",".csm-wrapper [data-csm-button-type='accept_selected'], .csm-wrapper [data-preferences-csm-button-type='accept_selected']"]}]}]}]}],[{"waitForVisible":["csm-cookie-consent",".csm-wrapper button"],"timeout":1000,"check":"none"}],{}],[1,"Cookie Information Banner",2,"",22,[667],[{"e":667}],[{"check":"any","v":668}],[{"eval":"EVAL_COOKIEINFORMATION_0"},{"wait":1000},{"if":{"v":669},"then":[{"h":667}]}],[{"cc":670}],{}],[1,"cookie-accordion-settings",2,"",22,[671],[{"e":672},{"e":673}],[{"v":674}],[{"c":674},{"wv":672},{"if":{"v":675},"then":[{"k":675}],"else":[{"all":true,"optional":true,"k":676},{"k":672}]},{"check":"none","timeout":3000,"wv":673}],[],{}],[1,"cookie-agree-banner",1,"",22,[677],[{"e":678}],[{"v":678}],[{"h":677}],[],{}],[1,"cookie-banner-element",2,"",22,[679],[{"e":679}],[{"visible":["cookie-banner-element#ckb","#ckb[role=\"dialog\"]"]}],[{"waitForThenClick":["cookie-banner-element#ckb","#ckn"]}],[],{}],[1,"cookie-bar-eu",2,"",22,[680,681],[{"e":682},{"e":683}],[{"v":680}],[{"if":{"v":684},"then":[{"k":684},{"timeout":2000,"optional":true,"wv":685}]},{"if":{"e":686},"then":[{"k":687}]},{"if":{"e":688},"then":[{"k":689}]},{"k":685}],[{"cc":690},{"cc":691}],{}],[1,"cookie-bar-frame",2,"",22,[680],[{"e":692}],[{"v":693}],[{"c":692}],[{"cc":694}],{}],[1,"cookie-box-notice",2,"",22,[],[{"e":695}],[{"v":695},{"negated":true,"e":696}],[{"c":695}],[{"any":[{"e":696},{"check":"none","timeout":2000,"wv":695}]}],{}],[1,"cookie-button-basic",2,"",22,[697],[{"e":698}],[{"v":699}],[{"c":698}],[{"check":"none","timeout":2000,"wv":699}],{}],[1,"cookie-consent-root",2,"",22,[700],[{"e":701}],[{"v":700}],[{"c":702},{"wv":703},{"if":{"e":704},"then":[{"k":705}]},{"if":{"e":706},"then":[{"k":707}]},{"k":703}],[{"cc":708}],{}],[1,"cookie-consent-spice",0,"",10,[709,710],[{"e":710}],[{"v":710}],[{"c":711}],[],{}],[1,"cookie-disclaimer-close",2,"",22,[712],[{"e":713}],[{"v":713}],[{"c":713},{"check":"none","timeout":2000,"wv":714}],[{"check":"none","v":714}],{}],[1,"cookie-info-banner",2,"",22,[715],[{"e":716}],[{"v":717}],[{"c":716}],[{"cc":718},{"negated":true,"cc":719}],{}],[1,"cookie-law-info",2,"",22,[720],[{"e":721},{"eval":"EVAL_COOKIE_LAW_INFO_DETECT"}],[{"v":721}],[{"h":720},{"eval":"EVAL_COOKIE_LAW_INFO_0"}],[{"negated":true,"cc":722}],{}],[1,"cookie-note-cosmetic",1,"",22,[723],[{"e":724},{"negated":true,"e":725}],[{"v":723}],[{"h":723}],[{"check":"none","v":723}],{}],[1,"cookie-notice-checkboxes",2,"",22,[726],[{"e":727}],[{"v":727}],[{"if":{"e":728},"then":[{"c":728}],"else":[{"if":{"e":729},"then":[{"all":true,"k":729}]},{"c":730}]}],[{"check":"none","v":730}],{}],[1,"cookie-notice-container",1,"",22,[731],[{"e":732}],[{"v":733}],[{"h":731}],[],{}],[1,"cookie-popup-close-cookies",2,"",22,[734],[{"e":735},{"e":736}],[{"e":737}],[{"eval":"EVAL_COOKIE_POPUP_CLOSE"},{"timeout":2000,"w":738}],[{"negated":true,"cc":739}],{}],[1,"cookie-popup-cookieno",2,"",22,[740],[{"e":741}],[{"v":734}],[{"c":741},{"check":"none","timeout":3000,"wv":734}],[],{}],[1,"cookie-popup-cookieok",1,"",22,[742],[{"e":743}],[{"v":734}],[{"h":734}],[],{}],[1,"cookie-pref-form",2,"",22,[744],[{"e":745}],[{"v":744}],[{"if":{"e":746},"then":[{"c":746}],"else":[{"c":747},{"wv":748},{"all":true,"optional":true,"k":749},{"c":748}]}],[],{}],[1,"cookie-script",2,"",22,[750,751],[{"e":752}],[{"v":753}],[{"if":{"e":754},"then":[{"wait":100},{"k":754}],"else":[{"if":{"e":755},"then":[{"k":755},{"timeout":3000,"optional":true,"wv":756},{"if":{"e":757},"then":[{"c":754}],"else":[{"if":{"v":758},"then":[{"if":{"e":759},"then":[{"all":true,"k":759}]},{"retry":6,"retryInterval":1000,"c":758}],"else":[{"k":760}]}]}],"else":[{"if":{"e":758},"then":[{"all":true,"optional":true,"k":759},{"k":758}],"else":[{"k":760}]}]}]}],[],{}],[1,"cookie-use-notice",2,"",22,[761],[{"e":762}],[{"v":762}],[{"c":762},{"check":"none","timeout":2000,"wv":761}],[{"cc":763}],{}],[1,"cookieacceptbar",1,"",22,[764],[{"e":764}],[{"v":764}],[{"h":764}],[],{}],[1,"cookiebot.be",2,"",22,[765],[{"e":766}],[{"v":765}],[{"c":766}],[{"cc":767}],{}],[1,"cookiecode",2,"",22,[768],[{"any":[{"e":769},{"e":768}]}],[{"visible":["cookiecode-banner",".cc_root > div"]}],[{"waitForThenClick":["cookiecode-banner",".cc_button_rejectall"]},{"waitForVisible":["cookiecode-banner",".cc_root > div"],"check":"none","timeout":2000}],[{"visible":["cookiecode-banner",".cc_root > div"],"check":"none"}],{}],[1,"cookieconsent2",2,"",22,[770,771],[{"e":772}],[{"e":773},{"e":774}],[{"if":{"e":775},"then":[{"c":775}],"else":[{"c":776},{"wait":500},{"all":true,"optional":true,"k":777},{"c":778}]}],[{"cc":779}],{}],[1,"cookieconsent2-legacy",2,"",22,[780],[{"e":781}],[{"e":782}],[{"c":783},{"timeout":1000,"optional":true,"w":784},{"if":{"e":784},"then":[{"all":true,"optional":true,"k":785},{"c":786}]}],[{"any":[{"cc":779},{"cc":787}]}],{}],[1,"cookieconsent3",2,"",22,[788],[{"e":788}],[{"v":789}],[{"if":{"e":790},"then":[{"c":790}],"else":[{"c":791},{"w":792},{"if":{"e":793},"then":[{"k":793}],"else":[{"all":true,"optional":true,"k":794},{"c":795}]}]}],[{"cc":779}],{}],[1,"cookiecuttr",0,"",10,[796],[{"e":797}],[{"check":"any","v":798}],[{"if":{"e":799},"then":[{"k":799}],"else":[{"h":796}]}],[],{}],[1,"cookiefirst.com",2,"",22,[800],[{"e":801}],[{"check":"any","v":802}],[{"if":{"e":803},"then":[{"k":803}],"else":[{"if":{"e":804},"then":[{"timeout":5000,"wv":804},{"k":804},{"wait":1500}],"else":[{"if":{"e":805},"then":[{"k":805},{"timeout":1000,"wv":806},{"eval":"EVAL_COOKIEFIRST_1"},{"wait":1000},{"k":807}],"else":[{"k":803}]}]}]}],[{"eval":"EVAL_COOKIEFIRST_0"}],{}],[1,"cookiehub",2,"",22,[808],[{"e":809}],[{"v":809}],[{"if":{"e":810},"then":[{"k":810},{"wv":811},{"if":{"e":812},"then":[{"k":812}],"else":[{"all":true,"optional":true,"k":813},{"k":814}]}],"else":[{"h":808}]}],[{"cc":815}],{}],[1,"cookieinfo",1,"",22,[816],[{"e":817}],[{"v":816}],[{"c":818}],[],{}],[1,"cookieinfo-zamknij",2,"",22,[819],[{"e":820}],[{"v":820}],[{"c":820}],[{"cc":821}],{}],[1,"cookiejs-banner",2,"",22,[822],[{"e":823}],[{"v":824}],[{"c":825}],[{"cc":826}],{}],[1,"cookiejs-modal",2,"",22,[822],[{"e":827}],[{"v":828}],[{"c":829}],[{"cc":830}],{}],[1,"cookielegit",2,"",22,[831],[{"e":831}],[{"v":832}],[{"if":{"e":833},"then":[{"c":833}],"else":[{"c":834},{"wv":835},{"optional":true,"k":836},{"optional":true,"k":837},{"k":835}]}],[{"cc":838},{"cc":839}],{}],[1,"cookieman",2,"",10,[840],[{"e":841}],[{"check":"any","v":841}],[{"if":{"e":842},"then":[{"retry":3,"retryInterval":500,"c":842}],"else":[{"c":843},{"timeout":2000,"optional":true,"wv":844},{"all":true,"optional":true,"k":845},{"retry":3,"retryInterval":500,"c":846}]}],[{"cc":847},{"timeout":2000,"check":"none","wv":841}],{}],[1,"cookiepermission-cp-overlay",0,"",10,[848],[{"e":849}],[{"v":848}],[{"c":849},{"check":"none","wv":848}],[{"cc":850}],{}],[1,"cookieprompter",0,"",10,[851],[{"e":851}],[{"v":851}],[{"if":{"e":852},"then":[{"k":852}],"else":[{"c":853}]},{"check":"none","wv":851}],[{"cc":854}],{}],[1,"cookiereports",2,"",22,[855,856],[{"e":857}],[{"v":855}],[{"eval":"EVAL_COOKIEREPORTS_OPT_OUT"}],[{"eval":"EVAL_COOKIEREPORTS_TEST"}],{}],[1,"cookies-and-content-security-policy",2,"",22,[858,859],[{"e":860}],[{"v":861}],[{"if":{"e":862},"then":[{"c":862}],"else":[{"c":863},{"c":864}]}],[{"cc":865}],{}],[1,"cookies-notification-progress",2,"",22,[866],[{"e":867}],[{"v":868}],[{"c":869}],[{"cc":870}],{}],[1,"cookies-tip-v1",2,"",22,[871],[{"e":872}],[{"v":871}],[{"c":872}],[{"timeout":1000,"check":"none","wv":871}],{}],[1,"cookiesbanner-preference",2,"",22,[873],[{"e":874}],[{"v":875}],[{"c":876},{"wv":877},{"all":true,"optional":true,"k":878},{"c":879}],[{"w":880},{"cc":881}],{}],[1,"cookiesck",2,"",22,[882,883],[{"e":884}],[{"v":882}],[{"c":885}],[{"check":"none","v":882}],{}],[1,"cookiesinfo-closecookies",2,"",22,[],[{"e":886}],[{"v":886}],[{"c":886}],[{"check":"none","timeout":2000,"wv":887}],{}],[1,"cookiesjsr",2,"",22,[888],[{"e":889}],[{"v":888}],[{"if":{"v":890},"then":[{"k":890}],"else":[{"c":891},{"wv":892},{"if":{"v":893},"then":[{"k":893}],"else":[{"all":true,"optional":true,"k":894},{"c":895}]}]},{"timeout":2000,"check":"none","wv":888}],[],{}],[1,"cookiesmodal-pl",2,"",22,[],[{"e":896},{"e":897}],[{"v":898}],[{"if":{"e":899},"then":[{"k":897}]},{"retry":3,"retryInterval":600,"c":900}],[{"cc":901},{"negated":true,"cc":902}],{}],[1,"cookiesplus",2,"",22,[903,904],[{"e":905}],[{"v":906}],[{"if":{"check":"any","v":907},"then":[{"k":907}],"else":[{"k":908},{"c":909}]},{"check":"none","timeout":5000,"wv":906}],[{"cc":910}],{}],[1,"cookietractor",2,"",22,[911],[{"e":912}],[{"v":912}],[{"all":true,"optional":true,"k":913},{"c":914}],[{"timeout":1000,"check":"none","wv":912}],{}],[1,"cookieyes",2,"",22,[915],[{"e":916}],[{"v":916}],[{"if":{"e":917},"then":[{"c":917}],"else":[{"if":{"e":918},"then":[{"c":918},{"w":919},{"all":true,"optional":true,"k":920},{"c":921},{"optional":true,"wv":922},{"optional":true,"c":923}],"else":[{"if":{"e":924},"then":[{"k":924},{"w":925},{"all":true,"optional":true,"k":926},{"c":927}],"else":[{"h":928}]}]}]}],[{"cc":929}],{}],[1,"cookieyes-legacy",2,"",22,[930],[{"e":930}],[{"v":930}],[{"if":{"v":931},"then":[{"c":931}],"else":[{"c":932},{"wv":933},{"all":true,"optional":true,"k":934},{"k":933}]}],[{"cc":935},{"any":[{"cc":936},{"cc":937}]}],{}],[1,"cookiez",2,"",22,[938],[{"e":939}],[{"v":940}],[{"c":940}],[{"wait":1000},{"cc":941}],{}],[1,"coolblue",0,"",10,[942],[{"e":943}],[{"v":944}],[{"c":945}],[],{}],[1,"cornerstone-brands",2,"",22,[946,947],[{"any":[{"e":948},{"e":949}]}],[{"any":[{"v":946},{"v":947}]}],[{"timeout":5000,"optional":true,"c":948},{"timeout":6000,"optional":true,"c":949}],[{"check":"none","timeout":2000,"wv":950}],{}],[1,"corona-in-zahlen.de",2,"",22,[951],[{"e":951}],[{"v":951}],[{"k":952},{"k":953}],[],{}],[1,"costco-travel",2,"",22,[],[{"e":954},{"e":955}],[{"v":956}],[{"c":954},{"wv":957},{"all":true,"optional":true,"k":958},{"all":true,"optional":true,"k":959},{"k":957}],[],{}],[1,"craft-cookie-consent",2,"",22,[960],[{"e":961}],[{"v":962}],[{"all":true,"optional":true,"k":963},{"if":{"v":964},"then":[{"k":964}],"else":[{"k":965},{"wv":966},{"if":{"v":967},"then":[{"k":967}],"else":[{"k":964}]}]}],[{"w":968}],{}],[1,"ct-ultimate-gdpr",2,"",22,[969],[{"e":969}],[{"timeout":30000,"wv":969}],[{"if":{"v":970},"then":[{"k":970}],"else":[{"if":{"v":971},"then":[{"k":971},{"c":972},{"k":973}],"else":[{"h":969}]}]}],[{"wait":500},{"cc":974}],{}],[1,"curseforge",1,"",22,[975],[{"e":976}],[{"v":976}],[{"h":975}],[],{}],[1,"cwarn",1,"",22,[977],[{"e":978}],[{"v":977}],[{"h":977}],[],{}],[1,"cz-eshop-cookies-consent",2,"",22,[979],[{"e":980}],[{"v":981}],[{"retry":10,"retryInterval":500,"c":980}],[{"cc":982},{"negated":true,"cc":983}],{}],[1,"dack365",2,"",22,[984],[{"e":985}],[{"v":986}],[{"c":986},{"c":987}],[{"check":"none","timeout":5000,"wv":988}],{}],[1,"daikin",2,"",22,[989],[{"e":990}],[{"v":989}],[{"c":990}],[{"cc":991}],{}],[1,"dailymotion-us",1,"",22,[992],[{"e":993}],[{"v":993}],[{"h":993}],[],{}],[1,"dandomain",0,"",22,[994],[{"e":995}],[{"v":994}],[{"wait":500},{"all":true,"optional":true,"k":996},{"c":995}],[{"cc":997}],{}],[1,"danskebank",0,"",10,[998],[{"e":999}],[{"v":1000}],[{"c":1001},{"check":"none","wv":1000}],[{"cc":1002}],{}],[1,"datagrail",2,"",22,[1003],[{"e":1003},{"exists":[".dg-consent-banner",".dg-app"]}],[{"v":1003}],[{"if":{"exists":[".dg-consent-banner","button.dg-button.reject_all, button.dg-button.accept_some"]},"then":[{"waitForThenClick":[".dg-consent-banner","button.dg-button.reject_all, button.dg-button.accept_some"]}],"else":[{"if":{"exists":[".dg-consent-banner",".dg-browser-signal-notice"]},"then":[{"if":{"exists":[".dg-consent-banner","button.dg-button.open_layer"]},"then":[{"waitForThenClick":[".dg-consent-banner","button.dg-button.open_layer"]},{"waitForThenClick":[".dg-consent-banner","button.dg-button.reject_all, button.dg-button.accept_some, button.dg-button.essential_only, button.dg-button.custom"]}],"else":[{"waitForThenClick":[".dg-consent-banner","button.dg-header-close"]}]}],"else":[{"waitForThenClick":[".dg-consent-banner","button.dg-button.open_layer"]},{"waitForThenClick":[".dg-consent-banner","button.dg-button.reject_all, button.dg-button.accept_some, button.dg-button.essential_only"]}]}]}],[{"any":[{"cc":1004},{"exists":[".dg-consent-banner",".dg-browser-signal-notice"]}]}],{}],[1,"datasign",0,"",22,[],[{"e":1005}],[{"visible":["#datasign_cmp__host","#datasign_cmp__cmp_summary"]}],[{"if":{"exists":["#datasign_cmp__host","#datasign_cmp__cmp_content input[type=checkbox]:not([disabled])"]},"then":[{"waitForThenClick":["#datasign_cmp__host","#datasign_cmp__config-button, #datasign_cmp__cmp_summary [aria-controls=datasign_cmp__cmp_content]"]},{"waitForVisible":["#datasign_cmp__host","#datasign_cmp__cmp_content_apply-button"]},{"click":["#datasign_cmp__host","#datasign_cmp__cmp_content input[type=checkbox]:checked:not([disabled])"],"all":true,"optional":true},{"click":["#datasign_cmp__host","#datasign_cmp__cmp_content_apply-button"]}],"else":[{"click":["#datasign_cmp__host","#datasign_cmp__cmp_summary .datasign__dialogCloseButton--index-module"]}]}],[{"waitForVisible":["#datasign_cmp__host","#datasign_cmp__cmp_summary"],"check":"none","timeout":3000}],{}],[1,"de-volksbank",2,"",22,[],[{"e":1006}],[{"e":1007}],[{"c":1008}],[{"cc":1009}],{}],[1,"dfactory-cookie-notice",2,"",22,[1010],[{"e":1011}],[{"v":1012}],[{"if":{"e":1013},"then":[{"c":1013}],"else":[{"c":1014}]},{"check":"none","timeout":1000,"optional":true,"wv":1015},{"if":{"v":1015},"then":[{"h":1015}]}],[{"cc":1016}],{}],[1,"didomi",2,"",22,[1017],[{"e":1018}],[{"check":"any","v":1019},{"negated":true,"e":1020}],[{"if":{"e":1021},"then":[{"c":1021}],"else":[{"if":{"e":1022},"then":[{"c":1023},{"c":1024}],"else":[{"eval":"EVAL_DIDOMI_OPT_OUT"}]}]}],[{"eval":"EVAL_DIDOMI_TEST"}],{}],[1,"diffuse-cookie-notice",2,"",22,[1025],[{"e":1026}],[{"v":1026}],[{"if":{"e":1027},"then":[{"k":1027}],"else":[{"k":1028},{"wv":1029},{"all":true,"optional":true,"k":1030},{"c":1031}]}],[{"negated":true,"cc":1032}],{}],[1,"dintel",2,"",22,[1033],[{"exists":["dnt-cookies",".dnt-cookies__footer"]}],[{"visible":["dnt-cookies",".dnt-cookies--is-open"]}],[{"waitForThenClick":["dnt-cookies",".dnt-cookies__footer dnt-button[type^=secondary]"]},{"waitForVisible":["dnt-cookies",".dnt-cookies--is-open"],"check":"none","timeout":2000,"optional":true}],[{"cc":1034}],{}],[1,"django-gdpr-cookie-consent",2,"",22,[1035,1036],[{"e":1037}],[{"v":1037}],[{"if":{"e":1038},"then":[{"c":1038}],"else":[{"c":1039},{"c":1040},{"k":1041}]},{"check":"none","timeout":10000,"wv":1042}],[{"cc":1043}],{}],[1,"dlibra",2,"",22,[],[{"e":1044},{"e":1045}],[{"v":1045}],[{"c":1045}],[{"cc":1046}],{}],[1,"dmgmedia",2,"",22,[1047],[{"e":1048}],[{"v":1048}],[{"c":1049},{"wv":1050},{"all":true,"c":1051},{"waitForThenClick":["[data-project=\"mol-fe-cmp\"] [class*=footer]","xpath///button[contains(., 'Save & Exit')]"]}],[],{}],[1,"dmgmedia-us",2,"",22,[1052],[{"e":1053}],[{"wv":1053}],[{"c":1054},{"wv":1055},{"c":1056},{"c":1057}],[],{}],[1,"dnb",2,"",22,[1058],[{"e":1059}],[{"v":1059}],[{"c":1059}],[{"cc":1060}],{}],[1,"dpgmedia-nl",2,"",22,[1061],[{"e":1061}],[{"visible":["#pg-shadow-host-dom","#pg-modal"]}],[{"if":{"visible":["#pg-shadow-host-dom","#pg-reject-btn"]},"then":[{"click":["#pg-shadow-host-dom","#pg-reject-btn"]}],"else":[{"waitForThenClick":["#pg-shadow-host-dom","#pg-configure-btn"]},{"waitForThenClick":["#pg-shadow-host-dom","#pg-reject-btn"]}]}],[],{}],[1,"dreamlab-cmp",2,"",22,[1062],[{"e":1063}],[{"v":1062}],[{"c":1064},{"c":1065}],[{"cc":1066}],{}],[1,"drouot-rgpd",2,"",22,[1067,1068],[{"e":1069}],[{"v":1067}],[{"c":1070}],[{"cc":1071}],{}],[1,"Drupal",2,"",22,[],[{"e":1072}],[{"v":1072}],[{"k":1073}],[],{}],[1,"duda-cookie-notification",0,"",10,[1074],[{"e":1075}],[{"v":1076}],[{"retry":3,"retryInterval":500,"c":1077}],[{"check":"none","v":1078}],{"intermediate":false}],[1,"e-file",2,"",22,[1079],[{"e":1080}],[{"v":1081}],[{"c":1081},{"wv":1080},{"all":true,"optional":true,"k":1082},{"k":1080}],[{"cc":1083},{"cc":1084}],{}],[1,"e-grip",2,"",22,[],[{"e":1085}],[{"v":1086}],[{"if":{"e":1087},"then":[{"c":1087}],"else":[{"c":1088},{"timeout":2000,"w":1089},{"if":{"e":1090},"then":[{"k":1091}]},{"k":1092}]}],[{"cc":1043},{"negated":true,"cc":1093}],{}],[1,"eagerly-tools-cookie",2,"",22,[1094,1095],[{"e":1094}],[{"v":1096}],[{"all":true,"optional":true,"k":1097},{"c":1098}],[{"check":"none","wv":1096}],{}],[1,"easy-cookie-info",1,"",22,[1099],[{"e":1099}],[{"v":1099}],[{"h":1099}],[],{}],[1,"ecbeing",1,"",22,[1100],[{"e":1101}],[{"v":1102}],[{"h":1102}],[],{}],[1,"eccmm",2,"",22,[],[{"exists":["#eccm-shadow-host",".eccmm"]}],[{"visible":["#eccm-shadow-host",".eccmm-dialog.eccmm-visible"]}],[{"waitForThenClick":["#eccm-shadow-host",".eccmm-dialog .eccmm-deny-all-btn--footer"]}],[{"waitForVisible":["#eccm-shadow-host",".eccmm-dialog"],"check":"none","timeout":2000}],{}],[1,"econda-pp2",0,"",22,[1103,1104],[{"e":1105}],[{"check":"any","v":1106}],[{"c":1106}],[{"cc":1107}],{}],[1,"educamadrid",2,"",22,[1108],[{"e":1109}],[{"v":1110}],[{"c":1111},{"c":1112}],[{"timeout":3000,"w":1113},{"cc":1114}],{}],[1,"ee-consent-notice",2,"",22,[1115],[{"e":1116}],[{"v":1117}],[{"if":{"e":1118},"then":[{"c":1118}],"else":[{"eval":"EVAL_EE_CONSENT_DECLINE_0"},{"c":1119}]}],[],{}],[1,"elsevier-pure",2,"",22,[1120],[{"e":1121}],[{"v":1121}],[{"c":1122}],[{"timeout":1000,"check":"none","wv":1121}],{}],[1,"Ensighten",2,"",22,[1123,1124],[{"any":[{"v":1125},{"v":1126}]}],[{"any":[{"v":1125},{"v":1126}]}],[{"wait":500},{"if":{"v":1125},"then":[{"if":{"check":"any","v":1127},"then":[{"c":1127}],"else":[{"if":{"check":"any","v":1128},"then":[{"c":1128},{"timeout":1000,"w":1126},{"all":true,"optional":true,"k":1129},{"c":1130}],"else":[{"c":1131}]}]}],"else":[{"all":true,"optional":true,"k":1129},{"c":1130}]}],[],{}],[1,"enzuzo",2,"",22,[1132],[{"e":1132}],[{"v":1132}],[{"if":{"v":1133},"then":[{"k":1133}],"else":[{"k":1134},{"c":1135}]}],[{"wait":500},{"cc":1136}],{}],[1,"epaas",2,"",22,[1137],[{"e":1137}],[{"visible":["epaas-consent-drawer-shell","section.consentDrawer"]}],[{"if":{"exists":["epaas-consent-drawer-shell","button.reject-button"]},"then":[{"waitForThenClick":["epaas-consent-drawer-shell","button.reject-button"]}],"else":[{"waitForThenClick":["epaas-consent-drawer-shell","button.personalize-button"]},{"waitFor":["epaas-consent-drawer-shell","epaas-policy-page-shell"]},{"waitFor":["epaas-consent-drawer-shell","epaas-policy-page-shell","label[class*='category-header__switch']"],"optional":true},{"click":["epaas-consent-drawer-shell","epaas-policy-page-shell","label.category-header__switch--on input"],"all":true,"optional":true},{"waitFor":["epaas-consent-drawer-shell","section.consentDrawer.layered button.accept-button"]},{"if":{"exists":["epaas-consent-drawer-shell","button.save-button"]},"then":[{"click":["epaas-consent-drawer-shell","button.save-button"]}],"else":[{"waitFor":["epaas-consent-drawer-shell","epaas-policy-page-shell","label.category-header__switch--off"]},{"click":["epaas-consent-drawer-shell","button.accept-button"]}]}]}],[{"cc":1138}],{}],[1,"erdee-media",2,"",22,[1139],[{"e":1139}],[{"v":1140}],[{"c":1141}],[],{}],[1,"ernesto",2,"",22,[1142],[{"e":1143}],[{"v":1142}],[{"c":1143}],[{"cc":1144}],{}],[1,"eset",0,"",22,[1145],[{"e":1146}],[{"v":1146}],[{"if":{"v":1147},"then":[{"k":1147}],"else":[{"k":1148},{"wv":1149},{"all":true,"optional":true,"k":1150},{"k":1149}]}],[{"wait":2000},{"cc":1151}],{}],[1,"etracker",2,"",22,[1152,1153],[{"e":1154}],[{"v":1154}],[{"c":1154}],[{"timeout":3000,"check":"none","wv":1152},{"cc":1155}],{}],[1,"etsy",2,"",22,[1156,1157],[{"e":1156}],[{"v":1156}],[{"k":1158},{"timeout":3000,"wv":1159},{"wait":1000},{"eval":"EVAL_ETSY_0"},{"eval":"EVAL_ETSY_1"}],[],{}],[1,"EU Cookie Law",1,"",22,[1160],[{"e":1161}],[{"wait":500},{"v":1161}],[{"h":1161}],[{"negated":true,"cc":1162}],{}],[1,"eu-cookie-compliance-banner",2,"",22,[],[{"e":1163}],[{"e":1163}],[{"k":1164}],[{"negated":true,"cc":1165}],{}],[1,"eu-cookie-compliance-legacy",1,"",22,[],[{"e":1166},{"negated":true,"e":1167},{"negated":true,"e":1163}],[{"v":1168}],[{"h":1169}],[{"check":"none","v":1169}],{}],[1,"eu-cookie-law-popup",2,"",22,[1170],[{"e":1171}],[{"check":"any","v":1171}],[{"c":1171}],[{"check":"none","timeout":2000,"wv":1171}],{}],[1,"EZoic",2,"",22,[1172],[{"e":1172}],[{"v":1172}],[{"wait":500},{"k":1173},{"w":1174},{"all":true,"optional":true,"k":1175},{"c":1176}],[{"cc":1177}],{}],[1,"fabrique-cookie-message",2,"",22,[1178],[{"e":1179}],[{"v":1179}],[{"c":1179}],[{"any":[{"cc":1180},{"cc":1181}]}],{}],[1,"fanatics",2,"",22,[1182],[{"e":1182}],[{"v":1182}],[{"c":1183}],[{"cc":1184}],{}],[1,"fastcmp",0,"",22,[1185],[{"e":1186}],[{"v":1186}],[{"waitForThenClick":["iframe#fast-cmp-iframe",".fast-cmp-home-refuse button"]}],[{"cc":1187}],{}],[1,"fastweb-cookie-center",2,"",22,[1188],[{"e":1189}],[{"v":1190}],[{"waitForThenClick":["iframe.ck_if","#Main > .close img"]},{"check":"none","timeout":5000,"wv":1188}],[{"check":"none","v":1191}],{}],[1,"fera-cookies",2,"",22,[1192],[{"e":1193}],[{"v":1194}],[{"if":{"v":1195},"then":[{"k":1195}],"else":[{"c":1196}]},{"timeout":2000,"optional":true,"c":1197}],[{"cc":1198},{"negated":true,"cc":1199}],{}],[1,"fever",2,"",22,[1200],[{"e":1201}],[{"v":1200}],[{"c":1201},{"if":{"e":1202},"then":[{"k":1203}]},{"c":1204}],[{"cc":1205}],{}],[1,"fever-cookie-advice",2,"",22,[1206],[{"e":1206}],[{"v":1206}],[{"c":1207},{"wv":1208},{"c":1209}],[{"wait":500},{"cc":1210}],{}],[1,"fides",2,"",22,[1211],[{"e":1212}],[{"v":1212},{"check":"none","v":1213},{"eval":"EVAL_FIDES_DETECT_POPUP"}],[{"w":1214},{"if":{"v":1215},"then":[{"retry":5,"retryInterval":500,"c":1216}],"else":[{"k":1217},{"retry":5,"retryInterval":500,"c":1218}]}],[],{}],[1,"finna",2,"",22,[1219],[{"e":1220}],[{"v":1220}],[{"retry":10,"retryInterval":500,"c":1220}],[],{}],[1,"finsweet",0,"",22,[1221],[{"any":[{"e":1221},{"exists":["[fs-consent-element=root]","[fs-consent-element=banner]"]}]}],[{"any":[{"v":1222},{"visible":["[fs-consent-element=root]","[fs-consent-element=banner] [fs-consent-element=allow]"]}]}],[{"wait":500},{"if":{"e":1223},"then":[{"k":1223}],"else":[{"if":{"exists":["[fs-consent-element=root]","[fs-consent-element=banner] [fs-consent-element=deny]"]},"then":[{"click":["[fs-consent-element=root]","[fs-consent-element=banner] [fs-consent-element=deny]"]}],"else":[{"h":1224}]}]}],[],{}],[1,"first-visit-notice",1,"",22,[1225],[{"e":1226}],[{"v":1225}],[{"h":1225}],[],{}],[1,"fixpart",2,"",22,[1227],[{"e":1228}],[{"v":1227}],[{"c":1229}],[{"cc":1230}],{}],[1,"flatsome-cookies",1,"",22,[1231],[{"e":1232}],[{"v":1233}],[{"h":1231}],[],{}],[1,"fnsp-cookieconsent",2,"",22,[1234],[{"e":1235}],[{"v":1236}],[{"c":1237}],[{"cc":1238}],{}],[1,"focal-cookie-bar",2,"",22,[],[{"e":1239}],[{"v":1239}],[{"c":1240}],[{"timeout":2000,"check":"none","wv":1241}],{}],[1,"ford-dse",2,"",22,[1242],[{"e":1243}],[{"v":1244}],[{"c":1243},{"w":1245}],[{"cc":1246}],{}],[1,"fullertonhotels.com",0,"",10,[],[{"exists":["#ifrmCookieBanner","#sp-decline"]}],[{"visible":["#ifrmCookieBanner","#sp-decline"]}],[{"wait":500},{"waitForThenClick":["#ifrmCookieBanner","#sp-decline"]}],[],{}],[1,"funding-choices",2,"",22,[1247],[{"e":1248}],[{"e":1249}],[{"if":{"e":1250},"then":[{"k":1250}],"else":[{"e":1251}]},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}],[],{}],[1,"fusedeck",2,"",22,[1254],[{"e":1255}],[{"v":1255}],[{"c":1255}],[{"timeout":1000,"check":"none","wv":1255},{"cc":1256},{"cc":1257}],{}],[1,"gallup",2,"",22,[1258],[{"e":1259}],[{"v":1259}],[{"c":1259},{"wait":500},{"c":1260}],[{"cc":1261}],{}],[1,"gameforge",2,"",22,[1262],[{"e":1263},{"e":1264}],[{"v":1265}],[{"c":1264},{"wv":1266},{"c":1267}],[{"cc":1268},{"cc":1269}],{}],[1,"gdpr-jp-notice",1,"",22,[1270],[{"e":1271}],[{"v":1270}],[{"h":1270}],[],{}],[1,"gdpsystem",2,"",22,[1272],[{"e":1273}],[{"v":1274}],[{"if":{"e":1275},"then":[{"c":1275}],"else":[{"c":1276},{"wv":1277},{"all":true,"optional":true,"k":1278},{"c":1279}]}],[{"check":"none","wv":1274}],{}],[1,"gear4music",2,"",10,[1280],[{"e":1281}],[{"v":1280}],[{"c":1282},{"check":"none","timeout":2000,"wv":1280}],[{"wait":1000},{"cc":1283}],{}],[1,"gemini.google.com",2,"",22,[1284],[{"e":1285}],[{"v":1284}],[{"c":1286}],[],{}],[1,"generalitat-catalunya",2,"",22,[1287],[{"e":1288}],[{"v":1288}],[{"c":1289},{"c":1290}],[{"cc":1291}],{}],[2,"getproven",1,"",22,[1292],[{"e":1293}],[{"v":1293}],[{"h":1292},{"removeClass":"cdk-global-scrollblock","selector":"html","optional":true}],[],{}],[1,"giustizia-it",2,"",22,[1294],[{"e":1295}],[{"v":1296}],[{"all":true,"optional":true,"k":1297},{"c":1298}],[{"cc":1299}],{}],[1,"gobasic",2,"",22,[1300],[{"e":1301}],[{"v":1301}],[{"c":1301}],[{"cc":1302}],{}],[1,"godaddy-privacy-widget",2,"",22,[1303],[{"exists":["#gtm_privacy","#privacy_widget"]}],[{"visible":["#gtm_privacy","#privacy_widget"]}],[{"waitForThenClick":["#gtm_privacy","#pw_decline"]}],[{"cc":1304}],{}],[1,"godaddy-website-builder",2,"",22,[1305],[{"e":1306}],[{"v":1307}],[{"c":1306}],[],{}],[1,"godaddy-website-builder-cosmetic",1,"",22,[1305],[{"e":1305},{"negated":true,"e":1306}],[{"v":1307}],[{"h":1305}],[],{}],[1,"google-consent-standalone",2,"",22,[],[{"e":1308},{"e":1309}],[{"v":1308}],[{"c":1310}],[],{}],[1,"google-cookiebar",0,"",22,[1311],[{"e":1311}],[{"v":1311}],[{"if":{"e":1312},"then":[{"k":1312}],"else":[{"h":1311}]}],[],{}],[1,"google.com",2,"",22,[1313],[{"e":1313},{"e":1314}],[{"v":1315}],[{"c":1315}],[{"cc":1316}],{}],[1,"gov.uk",2,"",22,[],[{"e":1317}],[{"e":1318}],[{"wait":300},{"if":{"visible":[".govuk-cookie-banner__message","xpath///button[contains(., 'Reject')] | //a[contains(., 'Reject')] | //input[contains(@value, 'Reject')] | //button[contains(., 'do not use analytics cookies')]"]},"then":[{"click":[".govuk-cookie-banner__message","xpath///button[contains(., 'Reject')] | //a[contains(., 'Reject')] | //input[contains(@value, 'Reject')] | //button[contains(., 'do not use analytics cookies')]"]}]},{"waitForVisible":[".govuk-cookie-banner__message","xpath///button[contains(., 'Hide')] | //a[contains(., 'Hide')] | //input[contains(@value, 'Hide')]"]},{"click":[".govuk-cookie-banner__message","xpath///button[contains(., 'Hide')] | //a[contains(., 'Hide')] | //input[contains(@value, 'Hide')]"]}],[],{}],[1,"gravito",2,"",22,[1319],[{"e":1320}],[{"v":1320}],[{"if":{"v":1321},"then":[{"k":1321}],"else":[{"c":1322},{"c":1323}]},{"check":"none","timeout":2000,"optional":true,"wv":1320}],[{"cc":1324}],{}],[1,"grrr-cookie-consent",2,"",22,[],[{"exists":["wookie-consent, cookie-consent","aside.js-cookie-bar form button"]}],[{"visible":["wookie-consent, cookie-consent","aside.js-cookie-bar[aria-hidden=false]"]}],[{"click":["wookie-consent, cookie-consent","aside.js-cookie-bar input[type=checkbox]:checked:not([disabled])"],"all":true,"optional":true},{"waitForThenClick":["wookie-consent, cookie-consent","aside.js-cookie-bar form button"],"retry":2}],[{"exists":["wookie-consent, cookie-consent","aside.js-cookie-bar[aria-hidden=true]"]}],{}],[1,"grupa-pracuj",0,"",22,[],[{"e":1325}],[{"check":"any","v":1325}],[{"if":{"e":1326},"then":[{"c":1327},{"wv":1328},{"all":true,"optional":true,"k":1329},{"c":1330}],"else":[{"c":1331},{"wv":1332},{"all":true,"optional":true,"k":1333},{"c":1334}]}],[{"any":[{"cc":1335},{"cc":1336}]}],{}],[1,"grupa-rmf",2,"",22,[1337],[{"e":1338}],[{"v":1337}],[{"wv":1339},{"k":1339},{"wv":1340},{"k":1340},{"wv":1341},{"if":{"e":1342},"then":[{"k":1341}]},{"wv":1343},{"k":1343},{"check":"none","wv":1337}],[],{}],[1,"gsb-cookie-banner",2,"",22,[1344],[{"e":1345}],[{"check":"any","v":1346}],[{"c":1346}],[{"cc":407}],{}],[1,"gsb-cookiebanner-selection",2,"",22,[1347,1348],[{"e":1349}],[{"v":1349}],[{"all":true,"optional":true,"k":1350},{"c":1349}],[{"cc":1351}],{}],[1,"guesty",0,"",22,[1352],[{"e":1353}],[{"v":1352}],[{"c":1354}],[{"cc":1355}],{}],[1,"gwo",2,"",22,[1356],[{"e":1356}],[{"v":1357}],[{"if":{"e":1358},"then":[],"else":[{"c":1359}]},{"w":1360},{"all":true,"optional":true,"k":1361},{"optional":true,"k":1362},{"k":1359}],[{"cc":1363}],{}],[1,"hacon-next-gen",2,"",22,[],[{"exists":["next-gen-map-based-route","next-gen-cookie-dialog"]}],[{"visible":["next-gen-map-based-route","next-gen-cookie-dialog next-gen-page.cookie-dialog"]}],[{"if":{"exists":["next-gen-map-based-route","next-gen-cookie-dialog input[type=checkbox]:checked"]},"then":[{"click":["next-gen-map-based-route","next-gen-cookie-dialog input[type=checkbox]:checked"],"all":true}]},{"waitForThenClick":["next-gen-map-based-route","next-gen-cookie-dialog next-gen-page-footer button[variant=secondary]"]}],[{"cc":1364}],{}],[1,"hallmark",2,"",22,[1365],[{"e":1366}],[{"v":1365}],[{"c":1366},{"wv":1367},{"k":1368},{"k":1367},{"check":"none","timeout":3000,"optional":true,"wv":1365}],[{"cc":1369}],{}],[1,"handelsbanken",2,"",22,[1370],[{"e":1371}],[{"v":1371}],[{"c":1372}],[{"cc":1373}],{}],[1,"healthline-media",2,"",22,[1374],[{"e":1375}],[{"e":1375}],[{"if":{"e":1376},"then":[{"k":1376}],"else":[{"wv":1377},{"k":1378}]}],[],{}],[1,"help-ch",2,"",22,[1379],[{"e":1380}],[{"v":1380}],[{"c":1380}],[],{}],[1,"hg-privacy",2,"",22,[1381],[{"e":1382}],[{"v":1382}],[{"c":1382}],[{"check":"none","timeout":2000,"wv":1382}],{}],[1,"hkdir",2,"",22,[1383],[{"e":1384},{"e":1385}],[{"v":1383}],[{"c":1386}],[{"cc":1387}],{}],[1,"hmgroup-turbocookie",2,"",22,[1388],[{"e":1389}],[{"v":1388}],[{"if":{"e":1390},"then":[{"c":1390}],"else":[{"c":1391},{"c":1392}]}],[{"wait":500},{"cc":1393}],{}],[1,"hmrc-tracking-consent",2,"",22,[1394],[{"e":1395}],[{"v":1395}],[{"c":1395},{"timeout":3000,"optional":true,"c":1396}],[{"cc":1397}],{}],[1,"holidaymedia",2,"",22,[1398],[{"e":1399}],[{"v":1398}],[{"timeout":2000,"c":1400}],[],{}],[1,"holidu",2,"",22,[1401],[{"e":1402}],[{"v":1401}],[{"c":1402}],[{"cc":1403},{"cc":1404}],{}],[1,"hometogo",2,"",22,[1405],[{"e":1406}],[{"v":1405}],[{"if":{"e":1407},"then":[{"c":1407}],"else":[{"c":1408},{"c":1409}]}],[{"cc":1043}],{}],[1,"hu-manity",2,"",22,[1410],[{"e":1411}],[{"v":1411}],[{"c":1412}],[],{}],[1,"hubspot",2,"",22,[],[{"e":1413}],[{"v":1413}],[{"if":{"e":1414},"then":[{"k":1414}],"else":[{"v":1415},{"k":1415}]}],[],{}],[1,"hurra-consent",2,"",22,[1416],[{"e":1417}],[{"v":1416}],[{"if":{"v":1418},"then":[{"k":1418}],"else":[{"c":1419}]}],[{"timeout":2000,"check":"none","wv":1416}],{}],[1,"ibkr",2,"",22,[1420],[{"e":1421}],[{"v":1420}],[{"if":{"v":1422},"then":[{"k":1422}],"else":[{"k":1421},{"c":1423}]}],[{"cc":1424}],{}],[1,"idxrcookies",2,"",22,[1425],[{"e":1426}],[{"v":1426}],[{"c":1426}],[],{}],[1,"ihavecookies",2,"",22,[1427],[{"e":1428}],[{"v":1427}],[{"c":1428},{"wv":1429},{"all":true,"optional":true,"k":1430},{"if":{"v":1431},"then":[{"k":1431}],"else":[{"k":1432}]},{"check":"none","timeout":2000,"optional":true,"wv":1427},{"if":{"e":1433},"then":[{"timeout":5000,"optional":true,"c":1434}]}],[{"cc":1435}],{}],[1,"ilovepdf",2,"",22,[],[{"e":1436}],[{"v":1436}],[{"c":1436},{"c":1437}],[{"cc":1438}],{}],[1,"imarina",1,"",22,[1439],[{"e":1440}],[{"v":1439}],[{"h":1439}],[],{}],[1,"impress-co-jp",2,"",22,[1441],[{"e":1442}],[{"v":1442}],[{"c":1442}],[{"cc":1443}],{}],[1,"imyfone",1,"",22,[1444],[{"e":1445}],[{"v":1444}],[{"h":1444}],[],{}],[1,"in2cookiemodal",2,"",22,[1446],[{"e":1446}],[{"v":1446}],[{"if":{"v":1447},"then":[{"k":1447}],"else":[{"all":true,"optional":true,"k":1448},{"c":1449}]},{"check":"none","timeout":2000,"optional":true,"wv":1446}],[{"cc":1450}],{}],[1,"incomit",2,"",22,[1451],[{"exists":["cookie-consent-element",".incom-cookie-module"]}],[{"visible":["cookie-consent-element",".incom-cookie-module #main-cookie-view"]}],[{"waitForThenClick":["cookie-consent-element","#main-cookie-view nav button.btn:not(#cookie-accept-all)"]}],[{"cc":1452}],{}],[1,"indy-systems",1,"",22,[1453],[{"e":1454}],[{"v":1453}],[{"h":1453}],[],{}],[1,"infomaniak-rgpd",2,"",22,[1455],[{"e":1455}],[{"visible":["module-rgpd-component",".modal"]}],[{"waitForThenClick":["module-rgpd-component",".buttons > button:nth-of-type(2)"],"retry":3}],[{"cc":1456}],{}],[1,"inmobi",2,"",22,[1457],[{"e":1458}],[{"v":1458}],[{"c":1459}],[{"cc":1460}],{}],[1,"insided",0,"",10,[1461],[{"e":1462}],[{"v":1462}],[{"c":1462}],[{"check":"none","v":1462}],{}],[1,"interface-medien-gebaeck",2,"",22,[1463],[{"e":1464}],[{"v":1464}],[{"if":{"e":1465},"then":[{"k":1465}],"else":[{"k":1466},{"timeout":3000,"wv":1467},{"all":true,"optional":true,"k":1468},{"k":1469}]}],[{"timeout":2000,"check":"none","wv":1463},{"cc":1470}],{}],[1,"interia",2,"",22,[1471],[{"e":1472}],[{"v":1471}],[{"c":1472},{"c":1473}],[{"check":"none","timeout":3000,"wv":1471}],{}],[1,"intermedia-cms-fsi",2,"",22,[1474],[{"e":1475}],[{"v":1474}],[{"c":1476}],[{"cc":1477}],{}],[1,"invision-guest-terms",1,"",22,[1478],[{"e":1479}],[{"v":1478}],[{"h":1478}],[],{}],[1,"ionos.de",2,"",22,[1480,1481],[{"e":1481}],[{"v":1481}],[{"if":{"v":1482},"then":[{"c":1482}],"else":[{"c":1483}]}],[{"check":"none","timeout":2000,"wv":1481}],{}],[1,"islington-council",2,"",22,[1484],[{"e":1485}],[{"v":1484}],[{"timeout":10000,"w":1486},{"c":1485},{"c":1487}],[{"cc":1488},{"cc":1489}],{}],[1,"iubenda",2,"",22,[1490],[{"e":1490}],[{"any":[{"v":1491},{"v":1492}]}],[{"if":{"e":1493},"then":[{"timeout":2000,"optional":true,"w":1494}]},{"if":{"e":1495},"then":[{"k":1495}],"else":[{"if":{"e":1496},"then":[{"c":1496},{"c":1497},{"c":1498}],"else":[{"if":{"e":1492},"then":[{"k":1492},{"c":1499},{"timeout":2000,"optional":true,"c":1500}],"else":[{"h":1490}]}]}]}],[{"any":[{"eval":"EVAL_IUBENDA_1"},{"cc":1501}]}],{}],[1,"jcookie",1,"",22,[1502],[{"e":1503}],[{"v":1504}],[{"h":1502}],[],{}],[1,"jetpack-eu-cookie-law",1,"",22,[1505],[{"e":1505}],[{"v":1505}],[{"h":1505}],[],{}],[1,"jobindex",2,"",22,[1506],[{"e":1506}],[{"v":1506}],[{"if":{"e":1507},"then":[{"all":true,"k":1507}]},{"c":1508}],[{"cc":656}],{}],[1,"jobmount",1,"",22,[1509],[{"e":1510}],[{"v":1509}],[{"h":1509}],[],{}],[1,"johnlewis.com",2,"",22,[1511],[{"e":1511}],[{"e":1511}],[{"k":1512},{"wait":500},{"all":true,"optional":true,"k":1513},{"k":1514}],[],{}],[1,"jokul-cookie-consent",2,"",22,[],[{"e":1515}],[{"v":1515}],[{"if":{"e":1516},"then":[{"c":1516}],"else":[{"if":{"e":1517},"then":[{"all":true,"k":1517}]},{"c":1515}]}],[{"cc":1518}],{}],[1,"jollyroom",2,"",22,[1519],[{"e":1520}],[{"v":1521}],[{"c":1522},{"if":{"e":1523},"then":[{"all":true,"k":1523}]},{"retry":5,"retryInterval":500,"c":1520}],[{"check":"none","v":1524}],{}],[1,"jpmorgan-chase",2,"",22,[1525],[{"e":1526}],[{"v":1526}],[{"c":1526}],[{"cc":1527}],{}],[1,"jquery-cookiepolicy",0,"",10,[1528],[{"e":1529}],[{"v":1528}],[{"if":{"e":1530},"then":[{"c":1530}],"else":[{"k":1531},{"wv":1532},{"all":true,"optional":true,"k":1533},{"c":1534}]}],[{"cc":1535}],{}],[1,"jquery.cookieBar",1,"",22,[1536],[{"e":1537}],[{"check":"any","v":1537}],[{"h":1536}],[{"check":"none","v":1537},{"negated":true,"cc":1538}],{}],[1,"jtl-consent-manager",2,"",22,[],[{"e":1539}],[{"v":1540}],[{"c":1541}],[{"timeout":2000,"check":"none","wv":1540}],{}],[1,"kamsoft-cookiesmanager",2,"",22,[1542],[{"e":1543}],[{"v":1543}],[{"if":{"e":1544},"then":[{"c":1544}],"else":[{"c":1545},{"wv":1546},{"all":true,"optional":true,"k":1547},{"k":1546}]}],[],{}],[1,"kaspersky-cookies-notification",1,"",22,[1548],[{"e":1549},{"e":1550}],[{"v":1550}],[{"h":1551}],[],{}],[1,"ketch",2,"",10,[1552,1553,1554],[{"any":[{"e":1552},{"e":1553},{"e":1554},{"e":1555}]}],[{"any":[{"v":1552},{"v":1553},{"v":1554}]}],[{"if":{"e":1556},"then":[{"c":1556},{"if":{"v":1557},"then":[{"k":1558}]}],"else":[{"if":{"e":1559},"then":[{"c":1559}],"else":[{"if":{"e":1560},"then":[{"if":{"e":1561},"then":[{"c":1561}],"else":[{"if":{"e":1562},"then":[{"k":1562}]}]}]}]}]},{"timeout":1000,"optional":true,"w":1563},{"if":{"e":1563},"then":[{"if":{"e":1564},"then":[{"c":1564}],"else":[{"all":true,"optional":true,"k":1565}]},{"k":1558}]}],[{"cc":1566}],{"intermediate":false}],[1,"kixell",2,"",22,[1567,1568],[{"e":1569}],[{"v":1569}],[{"c":1569}],[{"timeout":2000,"check":"none","wv":1568}],{}],[1,"klaxit-cookie-consent",2,"",22,[1570],[{"e":1571}],[{"v":1572}],[{"c":1573}],[{"cc":1574}],{}],[1,"klp-cookie-banner",2,"",22,[1575],[{"e":1575}],[{"v":1576}],[{"c":1577}],[{"wait":500},{"cc":1578}],{}],[1,"kolibri-cookie-widget",2,"",22,[1579],[{"e":1579}],[{"v":1579}],[{"c":1580},{"check":"none","timeout":5000,"wv":1579}],[{"cc":1581}],{}],[1,"krieger-consent-form",2,"",22,[1582],[{"e":1583}],[{"v":1584}],[{"all":true,"optional":true,"k":1585},{"c":1586}],[{"cc":1587}],{}],[1,"krown-cookie-banner",0,"",22,[1588],[{"e":1589}],[{"v":1589}],[{"c":1589}],[{"wait":500},{"eval":"EVAL_KROWN_COOKIE_BANNER_TEST"}],{}],[1,"kulturit-ccm",0,"",22,[1590],[{"exists":["#kit-ccm",".ccm-container dialog"]}],[{"visible":["#kit-ccm",".ccm-container dialog[open] .action-buttons"]}],[{"waitForThenClick":["#kit-ccm","dialog[open] .action-buttons button:not(.accept-selected):last-of-type"]}],[{"waitForVisible":["#kit-ccm",".ccm-container dialog .action-buttons"],"check":"none","timeout":2000}],{}],[1,"kunstmaan-cookie-bar",2,"",22,[1591],[{"e":1591}],[{"v":1592}],[{"c":1593},{"wv":1594},{"if":{"e":1595},"then":[{"all":true,"k":1595}]},{"k":1594}],[{"wait":1000},{"cc":1596}],{}],[1,"kwik-fit",0,"",22,[1597,1598],[{"e":1599}],[{"v":1600}],[{"c":1601},{"wv":1602},{"all":true,"optional":true,"k":1603},{"c":1604},{"check":"none","wv":1597}],[],{}],[1,"la7-cmp",2,"",22,[1605],[{"e":1606}],[{"v":1606}],[{"c":1606}],[{"cc":1607}],{}],[1,"lab-network-consent",2,"",22,[1608],[{"e":1609}],[{"v":1608}],[{"c":1609}],[{"cc":1610}],{}],[1,"landgate",2,"",22,[1611],[{"e":1612}],[{"v":1611}],[{"c":1613}],[{"check":"none","timeout":1000,"wv":1611}],{}],[1,"laravel-cc-banner",2,"",22,[1614],[{"e":1615}],[{"v":1616}],[{"c":1617},{"wv":1618},{"all":true,"optional":true,"k":1619},{"k":1618}],[],{}],[1,"laravel-cookie-consent",2,"",22,[1620],[{"e":1620}],[{"v":1620}],[{"c":1621},{"wv":1622},{"all":true,"optional":true,"k":1623},{"c":1624},{"check":"none","wv":1620}],[{"cc":1625}],{}],[1,"laravel-eu-cookie-consent",2,"",22,[1626],[{"e":1627}],[{"v":1626}],[{"if":{"v":1628},"then":[{"k":1628}],"else":[{"all":true,"optional":true,"k":1629},{"c":1630}]}],[],{}],[1,"lawwwing",2,"",22,[1631],[{"e":1631}],[{"v":1632}],[{"c":1633},{"check":"none","timeout":2000,"wv":1634}],[{"cc":1635}],{}],[1,"legally-ok",2,"",22,[1636],[{"exists":["#jmdCookieConsentWrapper","#cookieConsent"]}],[{"visible":["#jmdCookieConsentWrapper","#cookieConsent"]}],[{"waitForThenClick":["#jmdCookieConsentWrapper","#cookieConsent .js-select-none"]}],[{"cc":196}],{}],[1,"lg-cookiecontrol",2,"",22,[1637],[{"e":1638}],[{"v":1637}],[{"if":{"e":1639},"then":[{"k":1639}],"else":[{"c":1640}]}],[{"cc":1641}],{}],[1,"lia",2,"",22,[1642],[{"e":1642}],[{"e":1643},{"v":1642}],[{"c":1644}],[],{}],[1,"liferay-cookies-banner",2,"",22,[1645],[{"e":1645},{"negated":true,"e":1646}],[{"v":1645}],[{"c":1647}],[{"cc":1648}],{}],[1,"lineagrafica",1,"",22,[1649],[{"e":1649}],[{"e":1649}],[{"h":1649}],[],{}],[1,"lineagrafica-reject",2,"",22,[1650],[{"e":1651}],[{"v":1651}],[{"c":1651}],[{"check":"none","timeout":2000,"wv":1652}],{}],[1,"linkedin.com",2,"",22,[1653],[{"e":1653}],[{"v":1653}],[{"wv":1654},{"wait":500},{"c":1654}],[{"check":"none","wv":1653}],{}],[1,"localbiz-cookie-notice",1,"",22,[1655],[{"e":1656}],[{"v":1655}],[{"h":1655}],[],{}],[1,"lta",0,"",10,[1657],[{"e":1657}],[{"v":1657}],[{"c":1658},{"wv":1659},{"all":true,"optional":true,"k":1660},{"k":1661}],[{"cc":1662}],{}],[1,"macaron",2,"",22,[1663],[{"e":1663}],[{"v":1664}],[{"if":{"e":1665},"then":[{"k":1665}],"else":[{"c":1666},{"w":1667},{"wv":1668},{"all":true,"optional":true,"c":1669},{"c":1670}]}],[{"cc":1671}],{}],[1,"magefan",2,"",22,[1672],[{"e":1673}],[{"v":1672}],[{"c":1673}],[{"cc":1674}],{}],[1,"mars-cookies-prompt",2,"",22,[1675],[{"e":1676}],[{"v":1676}],[{"if":{"e":1677},"then":[{"k":1678}]},{"wv":1679},{"if":{"e":1680},"then":[{"all":true,"k":1680}]},{"k":1681}],[{"cc":1682}],{}],[1,"mco-consent",2,"",22,[1683,1684,1685,1686],[{"e":1687}],[{"v":1688}],[{"c":1688}],[{"cc":1689}],{}],[1,"mediamarkt.de",2,"",22,[1690,1691],[{"e":1692}],[{"e":1692}],[{"if":{"e":1693},"then":[{"k":1693}],"else":[{"all":true,"optional":true,"k":1694},{"c":1695}]}],[{"wait":1000},{"cc":1696}],{}],[1,"mediawiki-cookieconsent",2,"",22,[1697],[{"e":1697}],[{"v":1698}],[{"c":1699},{"wv":1700},{"all":true,"optional":true,"k":1701},{"k":1700}],[{"cc":1702}],{}],[1,"mensaje-cookies",2,"",22,[1703,1704],[{"e":1705},{"any":[{"e":1706},{"e":1707}]}],[{"v":1708}],[{"if":{"e":1706},"then":[{"c":1706}],"else":[{"c":1709},{"c":1707}]},{"check":"none","timeout":3000,"wv":1708}],[{"check":"none","v":1708}],{}],[1,"mercadolibre",0,"",22,[1710],[{"e":1710}],[{"v":1710}],[{"c":1711},{"waitFor":[".cookie-consent-banner-opt-out__modal iframe",".pp-cookies-item-switch .andes-ui-switch:not(.andes-ui-switch--disabled) input"],"timeout":10000},{"click":[".cookie-consent-banner-opt-out__modal iframe",".pp-cookies-item-switch .andes-ui-switch:not(.andes-ui-switch--disabled) input:checked"],"all":true},{"c":1712},{"check":"none","timeout":5000,"optional":true,"wv":1713}],[{"cc":1714},{"cc":1715}],{}],[1,"mercedes-benz-cmm",2,"",22,[1716],[{"exists":["cmm-cookie-banner",".cmm-cookie-banner__wrapper"]}],[{"visible":["cmm-cookie-banner",".cmm-cookie-banner__wrapper.visible"]}],[{"if":{"exists":["cmm-cookie-banner","wb7-button[data-test=handle-deny-button]"]},"then":[{"waitForThenClick":["cmm-cookie-banner","wb7-button[data-test=handle-deny-button]"]}],"else":[{"waitForThenClick":["cmm-cookie-banner","wb7-button[data-test=toggle-cookie-details]"]},{"waitForVisible":["cmm-cookie-banner","wb7-button[data-test=handle-confirm-selection-button]"]},{"click":["cmm-cookie-banner","input[data-test=handle-category-change]:checked:not([disabled])"],"all":true,"optional":true},{"waitForThenClick":["cmm-cookie-banner","wb7-button[data-test=handle-confirm-selection-button]"]}]}],[{"waitForVisible":["cmm-cookie-banner",".cmm-cookie-banner__wrapper.visible"],"timeout":2000,"check":"none"}],{}],[1,"meridiancu",2,"",22,[1717],[{"e":1718}],[{"v":1719}],[{"c":1720},{"wv":1721},{"optional":true,"k":1722},{"c":1723}],[{"cc":1724}],{}],[1,"meta-cookie-dialog",2,"",22,[1725,1726],[{"e":1727}],[{"v":1727}],[{"retry":3,"retryInterval":500,"c":1728},{"check":"none","wv":1728}],[],{}],[1,"meteored",2,"",22,[1729],[{"e":1730}],[{"v":1730}],[{"c":1731},{"retry":5,"retryInterval":500,"c":1732}],[{"timeout":1000,"check":"none","wv":1729},{"cc":1733}],{}],[1,"microsoft.com",2,"",22,[1734],[{"e":1734}],[{"e":1734}],[{"eval":"EVAL_MICROSOFT_0"}],[{"eval":"EVAL_MICROSOFT_2"}],{}],[2,"milestone-internet",1,"",22,[1735],[{"e":1736}],[{"v":1736}],[{"h":1735},{"removeClass":"pushItDown","selector":".pushItDown","optional":true}],[],{}],[1,"minitool",1,"",22,[1737],[{"e":1738}],[{"v":1737}],[{"h":1737}],[{"check":"none","v":1737}],{}],[1,"mirasvit-gdpr",2,"",22,[1739,1740,1741,1742],[{"e":1743}],[{"check":"any","v":1743}],[{"if":{"check":"any","v":1744},"then":[{"any":[{"k":1745},{"k":1746},{"k":1747}]}],"else":[{"any":[{"k":1748},{"k":1749}]},{"check":"any","timeout":5000,"wv":1750},{"all":true,"timeout":2000,"optional":true,"c":1751},{"any":[{"k":1752},{"k":1753},{"k":1754}]}]},{"check":"none","timeout":10000,"wv":1743}],[{"cc":1755},{"check":"none","v":1743}],{}],[1,"miteco",2,"",22,[1756,1757],[{"e":1758}],[{"v":1759}],[{"c":1758},{"wv":1760},{"if":{"e":1761},"then":[{"k":1762}]},{"k":1760}],[],{}],[1,"mittanbud",0,"",22,[],[{"e":1763}],[{"v":1764}],[{"c":1765}],[{"cc":1766},{"cc":306}],{}],[1,"mkdocs-material",2,"",22,[1767,1768],[{"e":1769}],[{"v":1770}],[{"all":true,"optional":true,"k":1771},{"c":1772}],[],{}],[1,"mobirise-cookies-alert",2,"",22,[1773],[{"e":1774}],[{"v":1773}],[{"retry":3,"retryInterval":1500,"c":1774}],[{"check":"none","timeout":4000,"wv":1773}],{}],[1,"mobirise-cookies-alert-cosmetic",1,"",22,[1773],[{"e":1773},{"negated":true,"e":1774}],[{"v":1773}],[{"h":1773}],[],{}],[1,"moebel-de-group",2,"",22,[1775],[{"e":1776}],[{"v":1776}],[{"retry":2,"retryInterval":3500,"c":1776}],[{"timeout":4000,"check":"none","wv":1776}],{}],[1,"moneysavingexpert.com",2,"",22,[],[{"e":1777}],[{"v":1777}],[{"k":1778},{"k":1779}],[],{}],[1,"Moove",2,"",22,[1780],[{"e":1780}],[{"v":1781}],[{"if":{"e":1782},"then":[{"k":1782}],"else":[{"if":{"e":1783},"then":[{"k":1783},{"wv":1784},{"eval":"EVAL_MOOVE_0"},{"k":1785}],"else":[{"h":1780}]}]}],[{"check":"none","v":1780}],{}],[1,"msg-cookie",1,"",22,[1786],[{"e":1787}],[{"v":1787}],[{"h":1788}],[],{}],[1,"multy-policy",2,"",22,[1789],[{"e":1790}],[{"v":1791}],[{"c":1790}],[{"check":"none","wv":1792},{"cc":1793}],{}],[1,"musti",2,"",22,[1794],[{"e":1795}],[{"v":1794}],[{"c":1796}],[{"check":"none","timeout":2000,"wv":1794}],{}],[1,"ncsoft-cookie-toast",2,"",22,[1797,1798],[{"e":1797}],[{"v":1799}],[{"c":1799}],[{"cc":1800}],{}],[1,"nhs.uk",2,"",22,[1801],[{"e":1801}],[{"e":1801}],[{"k":1802}],[],{}],[1,"niceshops",2,"",22,[1803],[{"e":1803}],[{"v":1803}],[{"c":1804}],[],{}],[1,"nikkeibp",2,"",22,[1805],[{"e":1806}],[{"v":1806}],[{"c":1806}],[{"timeout":1000,"check":"none","wv":1805}],{}],[1,"nnk-theme-cookie-bar",2,"",22,[1807],[{"e":1808}],[{"v":1809}],[{"c":1808}],[{"cc":1810}],{}],[1,"no-transit-consent",2,"",22,[1811],[{"e":1811}],[{"v":1811}],[{"c":1812}],[{"cc":1813}],{}],[1,"nowaera",2,"",22,[1814,1815],[{"e":1816}],[{"v":1817}],[{"c":1818},{"wv":1819},{"all":true,"optional":true,"k":1820},{"k":1819}],[{"cc":1821},{"cc":1822}],{}],[1,"npo-ccm",2,"",22,[1823],[{"any":[{"exists":["ccm-notification","#ccm_notification .ccm_btn--save"]},{"exists":["ccm-notification","#ccm_notification #ccm_close"]}]}],[{"visible":["ccm-notification","#ccm_notification"]}],[{"if":{"exists":["ccm-notification","#ccm_notification .ccm_btn--deny-all"]},"then":[{"click":["ccm-notification","#ccm_notification .ccm_btn--deny-all"]}],"else":[{"if":{"exists":["ccm-notification","#ccm_notification .ccm_btn--save"]},"then":[{"click":["ccm-notification","#ccm_notification input[type='radio'][value='false']"],"all":true,"optional":true},{"waitForThenClick":["ccm-notification","#ccm_notification .ccm_btn--save:not(.ccm_btn_disabled)"]}],"else":[{"waitForThenClick":["ccm-notification","#ccm_notification #ccm_close"]}]}]}],[],{}],[1,"nuxt-cookie-manager",2,"",22,[1824],[{"e":1825}],[{"v":1824}],[{"if":{"e":1826},"then":[{"c":1826}],"else":[{"all":true,"optional":true,"k":1827},{"c":1828}]}],[{"check":"none","timeout":2000,"wv":1824}],{}],[1,"nyu-langone",2,"",22,[1829],[{"e":1830}],[{"v":1831}],[{"c":1832}],[{"cc":1833}],{}],[1,"occ-gdpr",2,"",22,[1834],[{"e":1835}],[{"v":1836}],[{"c":1837},{"wv":1838},{"if":{"e":1839},"then":[{"all":true,"k":1839}]},{"k":1838}],[{"cc":1840}],{}],[1,"olx-cookie-notice",2,"",22,[1841],[{"e":1842}],[{"v":1841}],[{"c":1842}],[{"cc":1843}],{}],[1,"om",2,"",22,[1844,1845],[{"e":1846}],[{"e":1846}],[{"if":{"e":1847},"then":[{"c":1847}],"else":[{"all":true,"optional":true,"k":1848},{"c":1849}]}],[],{}],[1,"onecom-cookie-banner",1,"",22,[1850],[{"e":1851}],[{"v":1850}],[{"h":1850}],[],{}],[1,"opencmp",2,"",22,[],[{"exists":[".cmp-root-container","#cmp_consentDialog .cmp_ui .cmp_mainButtons"]}],[{"visible":[".cmp-root-container","#cmp_consentDialog .cmp_ui"]}],[{"if":{"exists":[".cmp-root-container",".cmp_ui .cmp_mainButtons .cmp_button:not(.cmp-button-accept-all)"]},"then":[{"click":[".cmp-root-container",".cmp_ui .cmp_mainButtons .cmp_button:not(.cmp-button-accept-all)"]}],"else":[{"click":[".cmp-root-container",".cmp_ui .cmp_mainButtons .cmp_saveLink a"]},{"waitFor":[".cmp-root-container",".cmp_ui .cmp_level1Container"],"timeout":3000},{"click":[".cmp-root-container",".cmp_ui .cmp_activateAll button:nth-child(2)"],"all":true,"optional":true},{"click":[".cmp-root-container",".cmp_ui .cmp_level1Container .cmp_levelItem:nth-child(2) > div"],"optional":true},{"waitFor":[".cmp-root-container",".cmp_ui .cmp_level1Container .cmp_levelItem.cmp_active:nth-child(2)"],"timeout":2000,"optional":true},{"click":[".cmp-root-container",".cmp_ui .cmp_activateAll button:nth-child(2)"],"all":true,"optional":true},{"click":[".cmp-root-container",".cmp_ui .cmp_mainButtons .cmp_saveLink a"]}]}],[{"waitForVisible":[".cmp-root-container","#cmp_consentDialog .cmp_ui"],"timeout":2000,"check":"none"}],{}],[1,"optum-legal-banner",2,"",22,[1852],[{"e":1853}],[{"v":1852}],[{"c":1853}],[{"check":"none","timeout":2000,"wv":1852}],{}],[1,"orejime",2,"",22,[1854,1855,1856],[{"e":1857}],[{"v":1857}],[{"if":{"e":1858},"then":[{"c":1859}],"else":[{"optional":true,"timeout":1000,"c":1860},{"c":1861}]}],[{"check":"none","timeout":2000,"wv":1857}],{}],[2,"orw-cookie-banner",1,"",22,[1862],[{"e":1862}],[{"v":1863}],[{"h":1862},{"removeClass":"cookie-not-accepted","selector":"body","optional":true},{"removeClass":"drawer-opt","selector":"body","optional":true},{"removeClass":"show-overlay","selector":"body","optional":true}],[],{}],[1,"osano",2,"",22,[1864],[{"e":1865}],[{"eval":"EVAL_OSANO_DETECT"},{"v":1866}],[{"if":{"e":1867},"then":[{"k":1867}],"else":[{"if":{"v":1868},"then":[{"k":1868}],"else":[{"h":1864}]}]}],[],{}],[1,"outdooractive",2,"",22,[1869],[{"e":1870}],[{"v":1870}],[{"retry":5,"retryInterval":500,"c":1870}],[{"timeout":2000,"check":"none","wv":1870}],{}],[1,"overleaf",2,"",22,[1871],[{"e":1872}],[{"v":1872}],[{"c":1873}],[{"cc":1874}],{}],[1,"pandectes",2,"",22,[1875,1876],[{"any":[{"e":1877},{"exists":["pandectes-cmp","dialog.notice"]}]}],[{"any":[{"v":1875},{"visible":["pandectes-cmp","dialog.notice"]}]}],[{"if":{"e":1877},"then":[{"if":{"v":1878},"then":[{"c":1878}],"else":[{"c":1879},{"wv":1880},{"k":1881},{"k":1880}]},{"optional":true,"h":1875}],"else":[{"if":{"visible":["pandectes-cmp","dialog.notice button.deny"]},"then":[{"waitForThenClick":["pandectes-cmp","dialog.notice button.deny"]}],"else":[{"waitForThenClick":["pandectes-cmp","dialog.notice button.preferences"]},{"waitForVisible":["pandectes-cmp","dialog.preferences"]},{"if":{"exists":["pandectes-cmp","dialog.preferences button.deny"]},"then":[{"click":["pandectes-cmp","dialog.preferences button.deny"]}],"else":[{"click":["pandectes-cmp","dialog.preferences button[role=switch][aria-checked=true]:not([disabled])"],"all":true,"optional":true},{"click":["pandectes-cmp","dialog.preferences button.custom"]}]}]}]}],[{"wait":500},{"eval":"EVAL_PANDECTES_TEST"}],{}],[1,"passle",2,"",22,[1882],[{"e":1883}],[{"v":1884}],[{"c":1885}],[{"wait":1000},{"cc":1886}],{}],[1,"paypal-us",2,"",22,[1887],[{"e":1888}],[{"v":1888}],[{"if":{"e":1889},"then":[{"retry":10,"retryInterval":500,"c":1889}],"else":[{"h":1888}]}],[{"wait":1000},{"cc":1890}],{}],[1,"paypal.com",2,"",22,[1891],[{"e":1891}],[{"v":1892}],[{"retry":10,"retryInterval":500,"c":1889}],[{"wait":500},{"cc":1890}],{}],[1,"paytronix",2,"",22,[1893],[{"e":1894}],[{"v":1893}],[{"c":1895}],[{"cc":1896}],{}],[1,"pe-cookies",2,"",22,[1897],[{"exists":["pe-cookies","#pecookies-continue-btn"]}],[{"visible":["pe-cookies",".pecookies__modal"]}],[{"waitForThenClick":["pe-cookies","#pecookies-continue-btn"]}],[{"cc":1898}],{}],[1,"pigu",2,"",22,[],[{"e":1899}],[{"v":1900}],[{"retry":10,"retryInterval":500,"c":1900}],[{"check":"none","timeout":2000,"wv":1900}],{}],[1,"pikpak",2,"",22,[1901],[{"e":1902}],[{"v":1903}],[{"c":1904},{"wv":1905},{"all":true,"optional":true,"k":1906},{"c":1907}],[{"any":[{"cc":1908},{"cc":1909}]}],{}],[1,"piwik-pro",2,"",22,[1910,1911,1912],[{"e":1913}],[{"check":"any","v":1914}],[{"if":{"e":1915},"then":[{"c":1915},{"timeout":1000,"optional":true,"c":1916}],"else":[{"if":{"v":1917},"then":[{"k":1917}],"else":[{"c":1918},{"timeout":2000,"wv":1919},{"if":{"v":1917},"then":[{"k":1917}],"else":[{"all":true,"optional":true,"k":1920},{"if":{"v":1921},"then":[{"k":1921}],"else":[{"k":1918}]}]}]}]}],[{"cc":1821},{"cc":1922}],{}],[1,"pl-bip-cookies",1,"",22,[1923],[{"e":1924}],[{"v":1925}],[{"h":1925}],[],{}],[1,"planned-parenthood",2,"",22,[1926],[{"e":1927},{"e":1928}],[{"v":1926}],[{"c":1927},{"wv":1929},{"c":1928}],[{"cc":1930}],{}],[1,"plentyshop",2,"",22,[1931],[{"e":1932}],[{"check":"any","v":1933}],[{"if":{"e":1934},"then":[{"c":1934}],"else":[{"c":1935}]}],[{"check":"none","v":1933},{"cc":1936}],{}],[1,"plumrocket-cookie-consent",2,"",22,[],[{"e":1937}],[{"v":1937},{"negated":true,"e":1938}],[{"if":{"e":1939},"then":[{"c":1939}],"else":[{"c":1940},{"c":1941}]}],[{"cc":1942}],{}],[1,"pmc",1,"",22,[1943],[{"e":1943}],[{"v":1943}],[{"h":1943}],[],{}],[1,"pmc-privacy-banner",2,"",22,[1944],[{"e":1944}],[{"v":1944}],[{"c":1945}],[{"check":"none","v":1944}],{}],[1,"police-uk",2,"",22,[1946],[{"e":1947}],[{"v":1947}],[{"c":1947},{"timeout":5000,"optional":true,"wv":1948},{"optional":true,"k":1948}],[{"cc":1949}],{}],[1,"polisen-se",0,"",10,[1950],[{"e":1951}],[{"v":1950}],[{"c":1952}],[{"check":"none","timeout":3000,"optional":true,"wv":1950},{"cc":1953}],{}],[1,"popupsmart-cookie-notice",1,"",22,[1954],[{"e":1955}],[{"v":1956}],[{"h":1954}],[],{}],[1,"pornhat",1,"",22,[1957],[{"v":1958}],[{"v":1958}],[{"h":1957}],[],{}],[1,"prestashop-advanced-cookie-banner",2,"",22,[1959],[{"e":1960}],[{"check":"any","v":1959}],[{"if":{"check":"any","v":1961},"then":[{"c":1961}],"else":[{"all":true,"optional":true,"k":1962},{"c":1963}]}],[{"cc":1964}],{}],[1,"pride.com",1,"",22,[1965],[{"e":1966}],[{"v":1966}],[{"h":1965}],[],{}],[1,"PrimeBox CookieBar",2,"",22,[680],[{"e":1967}],[{"check":"any","v":1967}],[{"optional":true,"k":1968},{"h":680}],[{"negated":true,"cc":1969}],{}],[1,"primeconsent",2,"",22,[1970],[{"exists":[".azpp-cookie-consent",".banner-main"]}],[{"visible":[".azpp-cookie-consent",".banner-main .button-group > button"]}],[{"waitForThenClick":[".azpp-cookie-consent",".banner-main .button-group > button:nth-of-type(2):nth-last-of-type(2)"]}],[{"any":[{"cc":1971},{"cc":1972}]}],{}],[1,"privacy-area",0,"",22,[1973],[{"e":1974},{"e":1975}],[{"v":1973}],[{"if":{"e":1976},"then":[{"k":1976}],"else":[{"all":true,"optional":true,"k":1977},{"k":1975}]},{"check":"none","timeout":3000,"wv":1973}],[{"cc":1978}],{}],[1,"privacylab-elmo",2,"",22,[1979],[{"e":1980}],[{"v":1981}],[{"c":1982}],[{"wait":500},{"cc":1983}],{}],[1,"pro-euclp-cookies-box",1,"",22,[1984],[{"e":1985}],[{"v":1984}],[{"h":1984}],[{"check":"none","v":1984}],{}],[1,"progorod",1,"",22,[1986],[{"e":1987}],[{"v":1986}],[{"h":1986}],[{"check":"none","v":1986}],{}],[1,"pubfactory",0,"",22,[1988],[{"e":1988}],[{"v":1988}],[{"timeout":20000,"optional":true,"w":1989},{"c":1990},{"check":"none","wv":1988}],[{"cc":1991}],{}],[1,"pubtech",2,"",22,[1992],[{"e":1992}],[{"v":1993}],[{"if":{"e":1994},"then":[{"k":1994}],"else":[{"k":1995}]}],[{"eval":"EVAL_PUBTECH_0"}],{}],[1,"purecookie-cosmetic",1,"",22,[1996],[{"e":1997}],[{"v":1996}],[{"h":1996}],[{"check":"none","v":1996}],{}],[1,"qtip-jgrowl-cookies",2,"",22,[],[{"e":1998}],[{"v":1998}],[{"c":1999}],[{"check":"none","timeout":2000,"wv":1998}],{}],[1,"quantcast",2,"",22,[2000],[{"e":2001}],[{"v":2002}],[{"if":{"e":2003},"then":[{"timeout":2000,"optional":true,"w":2004},{"all":true,"optional":true,"k":2005},{"timeout":2000,"optional":true,"w":2006},{"all":true,"optional":true,"k":2007},{"timeout":2000,"c":2008},{"timeout":2000,"optional":true,"c":2009}],"else":[{"if":{"e":2010},"then":[{"timeout":5000,"c":2011}],"else":[{"timeout":2000,"w":2012},{"if":{"e":2013},"then":[{"k":2013}],"else":[{"k":2014},{"wv":2015},{"all":true,"optional":true,"k":2016},{"click":[".qc-cmp2-main","xpath///button[contains(., 'REJECT ALL') or contains(., 'ALLE VERWERPEN') or contains(., 'ΑΠΟΡΡΙΠΤΩ ΤΑ ΠΑΝΤΑ') or contains(., 'RESPINGERE TOTALĂ') or contains(., 'ALLE ABLEHNEN') or contains(., 'ODRZUCENIE') or contains(., 'BLOQUEAR TODO') or contains(., 'REJEITAR TODOS') or contains(., 'RIFIUTA TUTTO') or contains(., 'TOUT REFUSER') or contains(., 'ОТКЛОНИТЬ ВСЕХ')]"],"optional":true},{"check":"none","timeout":1000,"optional":true,"wv":2017},{"if":{"v":2017},"then":[{"if":{"e":2018},"then":[{"k":2018}],"else":[{"waitForThenClick":[".qc-cmp2-main","xpath///button[contains(.,'SAVE & EXIT') or contains(.,'SALVA ED ESCI') or contains(.,'GUARDAR Y SALIR') or contains(.,'SPEICHERN & VERLASSEN')"],"timeout":5000}]}]}]}]}]}],[],{}],[1,"quick-cookie-consent",2,"",22,[2019],[{"e":2020}],[{"v":2020}],[{"c":2020},{"wv":2021},{"if":{"e":2022},"then":[{"k":2023}]},{"if":{"e":2024},"then":[{"k":2024}],"else":[{"k":2025}]}],[{"cc":2026},{"negated":true,"cc":2027},{"negated":true,"cc":2028},{"negated":true,"cc":2029}],{}],[1,"r42-consent-iframe",0,"",10,[],[{"exists":["#consent_iframe",".stsp__cookie-container #declineButton"]}],[{"v":2030},{"visible":["#consent_iframe",".stsp__cookie-container #declineButton"]}],[{"waitForThenClick":["#consent_iframe",".stsp__cookie-container #declineButton"]}],[{"cc":2031}],{}],[1,"r42-cookiebar",0,"",10,[2032],[{"e":2033}],[{"v":2034}],[{"c":2033}],[{"timeout":1000,"check":"none","wv":2033}],{}],[1,"r42-st-popup",0,"",10,[],[{"e":2035}],[{"v":2035}],[{"c":2035}],[{"timeout":1000,"check":"none","wv":2036}],{}],[1,"rabobank",2,"",22,[2037],[{"e":2037}],[{"v":2037}],[{"if":{"e":2038},"then":[{"retry":10,"retryInterval":500,"c":2038}],"else":[{"retry":10,"retryInterval":500,"c":2039}]}],[{"cc":2040}],{}],[1,"radboud-cookie-overlay",2,"",22,[],[{"e":2041}],[{"v":2042}],[{"c":2043}],[{"cc":2044}],{}],[1,"radio-canada",1,"",22,[2045],[{"e":2045}],[{"check":"any","v":2045}],[{"h":2045}],[],{}],[2,"rakshaos",0,"",22,[2046,2047],[{"e":2046}],[{"v":2046}],[{"if":{"e":2048},"then":[{"c":2048}],"else":[{"c":2049},{"c":2050},{"addStyle":"display: none !important","selector":"#raksha-consent-banner"}]}],[],{}],[1,"rambler",2,"",22,[2051],[{"e":2051}],[{"v":2051}],[{"c":2052}],[{"cc":2053}],{}],[1,"rcs-cpmt",2,"",22,[2054],[{"exists":["#_cpmt-iframe","#_cpmt"]}],[{"v":2054},{"visible":["#_cpmt-iframe","#_cpmt"]}],[{"waitForThenClick":["#_cpmt-iframe","#_cpmt-reject"]}],[],{}],[1,"rdc-concents",2,"",22,[2055,2056],[{"e":2057}],[{"v":2057}],[{"c":2057}],[{"negated":true,"e":2058}],{}],[1,"react-cookie-consent",2,"",22,[],[{"e":2059}],[{"v":2059}],[{"c":2059}],[{"timeout":1000,"check":"none","wv":2059}],{}],[1,"react-cookie-consent-cosmetic",1,"",22,[2060],[{"v":2061},{"negated":true,"e":2059},{"negated":true,"e":2062}],[{"v":2061}],[{"h":2063},{"optional":true,"h":2064}],[],{}],[1,"real-cookie-banner",0,"",10,[2065],[{"e":2066}],[{"v":2066}],[{"waitForThenClick":["div[consent-skip-blocker=\"1\"][id][data-bg] > dialog > div > div > div > div > div > a[role=button]:not([id])","xpath///span[contains(., ' ohne ') or contains(., 'without') or contains(., 'Ablehnen')]"]}],[{"timeout":1000,"check":"none","wv":2066}],{}],[1,"remove-cookie-notice",2,"",22,[2067],[{"e":2068}],[{"v":2069}],[{"c":2068},{"check":"none","timeout":2000,"wv":2070}],[{"check":"none","v":2070}],{}],[1,"reviq",2,"",22,[],[{"exists":["[data-reviq-cmp=host]","[data-reviq-cmp=banner]"]}],[{"visible":["[data-reviq-cmp=host]","[data-reviq-cmp=first-layer] [data-reviq-cmp=banner]"]}],[{"if":{"visible":["[data-reviq-cmp=host]","[data-reviq-cmp=banner] [data-cmp-action=reject]"]},"then":[{"click":["[data-reviq-cmp=host]","[data-reviq-cmp=banner] [data-cmp-action=reject]"]}],"else":[{"click":["[data-reviq-cmp=host]","[data-reviq-cmp=banner] [data-cmp-action=customize]"]},{"waitForThenClick":["[data-reviq-cmp=host]","[data-reviq-cmp=overlay] [data-cmp-action=reject]"]}]}],[{"waitForVisible":["[data-reviq-cmp=host]","[data-reviq-cmp=first-layer] [data-reviq-cmp=banner]"],"check":"none","timeout":2000}],{}],[1,"rijksoverheid-notification-bar",0,"",10,[2071],[{"e":2072}],[{"v":2073}],[{"c":2074}],[{"cc":2075}],{}],[1,"ring",2,"",22,[],[{"e":2076}],[{"v":2077}],[{"c":2076},{"wv":2078},{"all":true,"optional":true,"k":2079},{"c":2080}],[],{}],[1,"rws-app",2,"",22,[2081],[{"e":2081}],[{"v":2081}],[{"c":2082}],[{"cc":2083}],{}],[1,"sachsen-cookiebar",2,"",22,[2084],[{"e":2085}],[{"v":2086}],[{"c":2087}],[{"e":2088}],{}],[1,"sandstudio-cookie-tip",2,"",22,[2089],[{"e":2090}],[{"v":2089}],[{"c":2090}],[{"cc":2091}],{}],[1,"sankei-digital",0,"",10,[2092],[{"e":2093}],[{"v":2093}],[{"c":2093}],[{"cc":2094}],{}],[1,"sarmady",0,"",22,[2095,2096],[{"e":2097},{"e":2098}],[{"v":2098}],[{"c":2098}],[{"check":"none","timeout":2000,"wv":2099}],{}],[1,"sas",2,"",22,[2100],[{"e":2101}],[{"v":2102}],[{"c":2101}],[{"cc":656}],{}],[1,"savills",2,"",22,[2103],[{"e":2103}],[{"v":2104}],[{"c":2105},{"wv":2106},{"if":{"e":2107},"then":[{"k":2108}]},{"if":{"e":2109},"then":[{"k":2110}]},{"k":2111}],[{"cc":881}],{}],[1,"sc-cookie-banner",2,"",22,[2112],[{"e":2113}],[{"v":2114}],[{"c":2113}],[{"cc":2115}],{}],[1,"scottish-government-design-system",2,"",22,[2116],[{"e":2117}],[{"v":2117}],[{"c":2117}],[{"cc":2118}],{}],[1,"securiti-gpc-flyout",2,"",22,[2119],[{"e":2120}],[{"v":2119},{"negated":true,"e":2121}],[{"retry":2,"c":2122}],[{"check":"none","v":2123}],{}],[1,"sedlak-gdpr-cookie",2,"",22,[2124],[{"e":2125}],[{"v":2125}],[{"c":2125}],[{"cc":2126}],{}],[1,"set-group-pdpa",1,"",22,[2127],[{"e":2128}],[{"v":2127}],[{"h":2127}],[{"check":"none","v":2127}],{}],[1,"setupad",2,"",22,[2129],[{"e":2130}],[{"v":2130}],[{"if":{"e":2131},"then":[{"c":2131}],"else":[{"c":2132},{"wv":2133},{"all":true,"optional":true,"k":2134},{"c":2131}]},{"check":"none","wv":2129}],[{"cc":2135}],{}],[1,"sg-cookie-optin",2,"",22,[],[{"e":2136}],[{"check":"any","v":2137}],[{"c":2137}],[{"cc":2138}],{}],[1,"sg-cookies",2,"",22,[2139],[{"e":2139}],[{"v":2140},{"v":2139},{"e":2141}],[{"if":{"e":2142},"then":[{"c":2142},{"check":"none","timeout":2000,"wv":2139}],"else":[{"if":{"e":2143},"then":[{"k":2143},{"check":"none","timeout":2000,"wv":2139}],"else":[{"all":true,"optional":true,"k":2144},{"k":2145}]}]}],[{"cc":2146},{"cc":2147}],{}],[1,"shoper",2,"",22,[2148],[{"e":2149}],[{"v":2149}],[{"c":2149}],[{"check":"none","timeout":1000,"wv":2149}],{}],[1,"shopgold",2,"",22,[2150,2151],[{"e":2152}],[{"any":[{"v":2153},{"v":2154}]}],[{"if":{"v":2153},"then":[{"if":{"e":2155},"then":[{"c":2155}],"else":[{"k":2156},{"wv":2151},{"all":true,"optional":true,"k":2157},{"k":2158}]}],"else":[{"c":2154}]}],[{"cc":2159}],{}],[1,"shopify",0,"",22,[2160],[{"e":2160}],[{"v":2160}],[{"c":2161}],[{"eval":"EVAL_SHOPIFY_TEST"}],{}],[1,"shopify-dux",0,"",22,[2162],[{"e":2163}],[{"v":2164}],[{"c":2163}],[{"timeout":2000,"w":2165}],{}],[1,"shopware",2,"",22,[2166],[{"e":2167}],[{"v":2166}],[{"if":{"e":2168},"then":[{"c":2169}],"else":[{"c":2170},{"c":2171}]}],[{"timeout":2000,"check":"none","wv":2166},{"wait":500},{"cc":2172}],{}],[1,"shouldianswer",1,"",10,[2173],[{"e":2173}],[{"v":2174}],[{"h":2173}],[],{}],[1,"shueisha-gigaviewer",2,"",22,[2175],[{"e":2176}],[{"v":2177}],[{"c":2178}],[{"timeout":1000,"check":"none","wv":2175}],{}],[1,"shueisha-hpplus",2,"",22,[2179],[{"e":2180}],[{"check":"any","v":2179}],[{"c":2180}],[{"timeout":2000,"check":"none","wv":2179}],{}],[1,"silktide",2,"",22,[2181,2182],[{"e":2181}],[{"v":2181}],[{"if":{"e":2183},"then":[{"k":2183}],"else":[{"k":2184},{"c":2185}]}],[{"check":"none","timeout":2000,"wv":2181}],{}],[1,"simpleview-cookie-banner",1,"",22,[2186,2187],[{"e":2188}],[{"check":"any","v":2189}],[{"h":2190}],[],{}],[1,"Sirdata",0,"",22,[2191],[{"e":2191}],[{"check":"any","v":2192}],[{"if":{"exists":["#sd-cmp","xpath///button[contains(., 'Do not accept') or contains(., 'Acceptera inte') or contains(., 'No aceptar') or contains(., 'Ikke acceptere') or contains(., 'Nicht akzeptieren') or contains(., 'Не приемам') or contains(., 'Να μην γίνει αποδοχή') or contains(., 'Niet accepteren') or contains(., 'Nepřijímat') or contains(., 'Nie akceptuj') or contains(., 'Nu acceptați') or contains(., 'Não aceitar') or contains(., 'Continuer sans accepter') or contains(., 'Non accettare') or contains(., 'Nem fogad el')]"]},"then":[{"waitForThenClick":["#sd-cmp","xpath///button[contains(., 'Do not accept') or contains(., 'Acceptera inte') or contains(., 'No aceptar') or contains(., 'Ikke acceptere') or contains(., 'Nicht akzeptieren') or contains(., 'Не приемам') or contains(., 'Να μην γίνει αποδοχή') or contains(., 'Niet accepteren') or contains(., 'Nepřijímat') or contains(., 'Nie akceptuj') or contains(., 'Nu acceptați') or contains(., 'Não aceitar') or contains(., 'Continuer sans accepter') or contains(., 'Non accettare') or contains(., 'Nem fogad el')]"]}],"else":[{"if":{"exists":["#sd-cmp","xpath///span[contains(., 'Задайте вашите избори') or contains(., 'Nastavit vaše volby') or contains(., 'Angiv dine valg') or contains(., 'Ihre Auswahl treffen') or contains(., 'Ορίστε τις επιλογές σας') or contains(., 'Set your choices') or contains(., 'Establecer preferencias') or contains(., 'Paramétrer vos choix') or contains(., 'Válassza ki a beállításokat') or contains(., 'Imposta le tue scelte') or contains(., 'Stel uw keuzes in') or contains(., 'Ustaw swoje wybory') or contains(., 'Definir suas escolhas') or contains(., 'Setați-vă opțiunile') or contains(., 'Ställ in dina val')]"]},"then":[{"waitForThenClick":["#sd-cmp","xpath///span[contains(., 'Задайте вашите избори') or contains(., 'Nastavit vaše volby') or contains(., 'Angiv dine valg') or contains(., 'Ihre Auswahl treffen') or contains(., 'Ορίστε τις επιλογές σας') or contains(., 'Set your choices') or contains(., 'Establecer preferencias') or contains(., 'Paramétrer vos choix') or contains(., 'Válassza ki a beállításokat') or contains(., 'Imposta le tue scelte') or contains(., 'Stel uw keuzes in') or contains(., 'Ustaw swoje wybory') or contains(., 'Definir suas escolhas') or contains(., 'Setați-vă opțiunile') or contains(., 'Ställ in dina val')]"]},{"waitForThenClick":["#sd-cmp","xpath///span[contains(., 'Отхвърлям всичко') or contains(., 'Odmítnout vše') or contains(., 'Afvis alt') or contains(., 'Alle ablehnen') or contains(., 'Απόρριψη όλων') or contains(., 'Reject all') or contains(., 'Rechazar todo') or contains(., 'Tout refuser') or contains(., 'Mind elutasítása') or contains(., 'Rifiuta tutto') or contains(., 'Alles weigeren') or contains(., 'Odrzuć wszystkie') or contains(., 'Rejeitar todos') or contains(., 'Respingeți toate') or contains(., 'Avvisa allt')]"]}],"else":[{"check":"any","wv":2193},{"k":2193}]}]}],[],{}],[1,"site-notifications-cookie-usage",1,"",22,[2194],[{"e":2194}],[{"v":2194}],[{"h":2194}],[],{}],[1,"sitecore-privacy-warning",2,"",22,[2195],[{"e":2196}],[{"v":2195}],[{"c":2197}],[{"check":"none","timeout":1000,"wv":2195}],{}],[1,"sitepark-sitekit",2,"",22,[2198],[{"e":2198}],[{"v":2198}],[{"if":{"e":2199},"then":[{"timeout":5000,"optional":true,"w":2200},{"retry":5,"retryInterval":500,"c":2201}],"else":[{"h":2198}]}],[],{}],[1,"sitevision",2,"",22,[2202],[{"e":2202}],[{"v":2202}],[{"if":{"e":2203},"then":[{"k":2203}],"else":[{"k":2204},{"wv":2205},{"all":true,"optional":true,"k":2206},{"k":2205}]}],[{"check":"none","timeout":2000,"wv":2202}],{}],[1,"sitevision-cookie-consent",2,"",22,[2207],[{"e":2207}],[{"v":2207}],[{"if":{"e":2208},"then":[{"k":2208}],"else":[{"k":2209},{"wv":2210},{"all":true,"optional":true,"k":2211},{"k":2210}]}],[],{}],[1,"sitevision-iw-cookie",2,"",22,[2212],[{"e":2212}],[{"v":2212}],[{"if":{"e":2213},"then":[{"k":2214}],"else":[{"k":2215},{"wv":2216},{"all":true,"optional":true,"k":2217},{"k":2218}]}],[],{}],[1,"skisport",0,"",22,[],[{"e":2219}],[{"v":2220}],[{"c":2221},{"wv":2222},{"all":true,"optional":true,"k":2223},{"c":2224}],[{"cc":2225},{"cc":2226},{"cc":2227}],{}],[1,"skogforsk",2,"",22,[2228],[{"e":2229}],[{"v":2229}],[{"c":2229}],[{"cc":2230},{"negated":true,"cc":2231}],{}],[1,"skovborghogh-cookies",0,"",10,[2232],[{"e":2233}],[{"v":2234}],[{"c":2235},{"check":"none","timeout":3000,"optional":true,"wv":2236}],[{"cc":2237}],{}],[1,"smartstore",2,"",22,[2238],[{"e":2239}],[{"v":2238}],[{"all":true,"optional":true,"k":2240},{"c":2241},{"check":"none","timeout":5000,"wv":2238}],[{"cc":2242}],{}],[1,"smartweb",0,"",10,[2243],[{"e":2244}],[{"v":2245}],[{"all":true,"optional":true,"k":2246},{"c":2244}],[{"cc":2247}],{}],[1,"snigel",2,"",22,[],[{"e":2248}],[{"v":2248}],[{"k":2249},{"k":2250}],[{"cc":2251}],{}],[1,"socialfunders",2,"",22,[2252],[{"e":2253},{"e":2254}],[{"v":2252}],[{"c":2253}],[],{}],[1,"sogei-cookiebar",0,"",22,[2255],[{"e":2256}],[{"v":2256}],[{"c":2257}],[{"cc":2258}],{}],[1,"soleil-sitevision-cookie-message",2,"",22,[2259],[{"e":2260}],[{"v":2260}],[{"c":2260}],[{"check":"none","v":2259}],{}],[1,"somerset-council",0,"",10,[],[{"e":2261}],[{"v":2262}],[{"c":2262}],[{"cc":2263}],{}],[1,"soteshop",2,"",22,[2264,2265],[{"e":2266}],[{"check":"any","v":2266}],[{"if":{"e":2267},"then":[{"c":2267}],"else":[{"k":2268}]},{"check":"none","wv":2266}],[{"if":{"e":2267},"then":[{"cc":2269},{"cc":2270}],"else":[{"cc":2271}]}],{}],[3,"sourcepoint-top",2,"",10,[2272],[{"e":2272}],[{"v":2272}],[{"stylesheet":"body > div[id^='sp_message_container_'] { visibility: hidden !important; z-index: -1 !important; pointer-events: none !important; }","stylesheetId":"sourcepoint-top-hide"},{"stylesheet":"html.sp-message-open { height: auto !important; width: auto !important; } html.sp-message-open body { position: relative !important; overflow: auto !important; margin-top: 0 !important; top: auto !important; left: auto !important; right: auto !important; }","stylesheetId":"sourcepoint-top-scroll-unlock"},{"removeClass":"sp-message-open","selector":"html","optional":true},{"eval":"EVAL_SOURCEPOINT_RESTORE_SCROLL","optional":true}],[],{}],[1,"spaggiari-pvw",0,"",10,[2273],[{"e":2274}],[{"v":2274}],[{"c":2274}],[],{}],[1,"sparebank1-optin",2,"",22,[2275],[{"e":2276}],[{"v":2275}],[{"c":2277}],[{"check":"none","timeout":2000,"wv":2275}],{}],[1,"sport7-popup-cookie",2,"",22,[2278],[{"e":2279}],[{"v":2280}],[{"retry":5,"retryInterval":500,"c":2281}],[{"check":"none","timeout":2000,"wv":2280}],{}],[1,"squarespace-cookie-banner",2,"",22,[2282],[{"e":2283}],[{"v":2284}],[{"if":{"e":2285},"then":[{"c":2285}],"else":[{"c":2286},{"wv":2287},{"all":true,"optional":true,"k":2288},{"c":2289}]}],[{"timeout":1000,"check":"none","wv":2284}],{}],[1,"squarespace-cookie-notice",1,"",22,[2282],[{"e":2290},{"negated":true,"e":2291}],[{"v":2292}],[{"h":2282}],[],{}],[1,"squiz",0,"",10,[340],[{"e":2293}],[{"v":2293}],[{"c":2294}],[{"wait":500},{"cc":2295}],{}],[1,"statamic-peak",2,"",22,[],[{"e":2296}],[{"v":2297}],[{"if":{"e":2298},"then":[{"if":{"v":2299},"then":[{"k":2299}]},{"c":2298}],"else":[{"all":true,"optional":true,"k":2300},{"c":2301}]}],[{"timeout":2000,"check":"none","wv":2297}],{}],[1,"steampowered.com",2,"",22,[],[{"e":2302},{"v":2302}],[{"v":2302}],[{"k":2303}],[{"wait":1000},{"eval":"EVAL_STEAMPOWERED_0"}],{}],[1,"stellantis-psa",2,"",22,[2304,2305],[{"e":2306}],[{"v":2306}],[{"if":{"e":2307},"then":[{"c":2307}],"else":[{"if":{"v":2308},"then":[{"all":true,"optional":true,"k":2309},{"c":2308}],"else":[{"c":2310}]}]},{"check":"none","timeout":3000,"wv":2304}],[{"cc":2311},{"cc":2312}],{}],[1,"stepstone-ccm",2,"",22,[2313],[{"e":2314}],[{"v":2315}],[{"c":2316},{"timeout":2000,"optional":true,"c":2317}],[{"cc":2318}],{}],[1,"stockholm-stad",2,"",22,[2319],[{"e":2320}],[{"v":2319}],[{"c":2321},{"timeout":2000,"wv":2322},{"all":true,"optional":true,"k":2323},{"k":2324}],[{"cc":2325}],{}],[1,"stright",2,"",22,[2326,2327],[{"e":2326}],[{"v":2326}],[{"if":{"v":2328},"then":[{"c":2328}],"else":[{"c":2329},{"wv":2327},{"if":{"e":2330},"then":[{"c":2330}],"else":[{"all":true,"optional":true,"k":2331},{"c":2332}]}]},{"check":"none","wv":2326}],[{"check":"none","v":2326}],{}],[1,"strip2-usersporn",1,"",22,[2333],[{"e":2334}],[{"check":"any","v":2335}],[{"h":2335}],[],{}],[1,"stripchat.com",0,"",22,[2336],[{"v":2337}],[{"v":2336}],[{"timeout":5000,"optional":true,"w":2338},{"c":2337},{"timeout":1500,"optional":true,"wv":2339},{"if":{"check":"none","v":2339},"then":[{"k":2337}]},{"c":2340}],[{"wait":500},{"cc":2341}],{}],[1,"studioibizz-cookieconsent",2,"",22,[2342],[{"e":2342}],[{"v":2343}],[{"if":{"e":2344},"then":[{"c":2344}],"else":[{"h":2345}]}],[],{}],[1,"substack",0,"",12,[],[{"e":2346}],[{"v":2346}],[{"waitForThenClick":[".pencraft","xpath///button[contains(., 'Only Necessary') or contains(., 'Reject')]"]}],[{"cc":2347}],{}],[1,"summitracing",1,"",10,[2348],[{"e":2349}],[{"v":2349}],[{"h":2348}],[],{}],[1,"supercontable",2,"",22,[2350],[{"e":2351}],[{"v":2352}],[{"c":2353},{"wv":2354},{"if":{"e":2355},"then":[{"all":true,"k":2355}]},{"k":2354},{"check":"none","wv":2350}],[{"wait":500},{"any":[{"cc":2356},{"cc":2357}]}],{}],[1,"swedbank-ui-cookie-consent",2,"",22,[],[{"e":2358}],[{"v":2358}],[{"c":2358}],[{"timeout":1000,"check":"none","wv":2358}],{}],[1,"swis-avg",2,"",22,[2359],[{"e":2360}],[{"v":2361}],[{"if":{"e":2362},"then":[{"k":2362},{"wv":2363}]},{"if":{"e":2364},"then":[{"k":2364}]},{"if":{"e":2365},"then":[{"k":2365}]},{"c":2366}],[{"cc":2367},{"cc":2368}],{}],[1,"swisscom-ecare",2,"",22,[2369],[{"e":2370}],[{"v":2371}],[{"if":{"v":2372},"then":[{"retry":3,"retryInterval":500,"c":2372}],"else":[{"k":2373},{"wv":2374},{"all":true,"optional":true,"k":2375},{"retry":3,"retryInterval":500,"c":2376}]},{"check":"none","wv":2371}],[{"cc":2377}],{}],[1,"synology",0,"",22,[2378],[{"e":2378}],[{"v":2378}],[{"c":2379},{"wv":2380},{"all":true,"optional":true,"k":2381},{"c":2382}],[{"cc":2383},{"cc":2384}],{}],[1,"t-cookie-bar",2,"",22,[2385],[{"e":2386}],[{"v":2386}],[{"c":2386},{"timeout":8000,"optional":true,"wv":2387},{"if":{"v":2387},"then":[{"k":1250},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[{"check":"none","timeout":1000,"wv":2388},{"check":"none","timeout":2000,"wv":2387}],{}],[1,"tagconcierge",2,"",22,[2389],[{"e":2389}],[{"v":2390}],[{"if":{"v":2391},"then":[{"k":2391}],"else":[{"c":2392},{"wv":2393},{"if":{"e":2394},"then":[{"k":2394}],"else":[{"all":true,"optional":true,"k":2395},{"c":2396}]}]}],[{"any":[{"check":"none","v":2389},{"check":"none","v":2397}]}],{}],[1,"tallink",2,"",22,[2398],[{"e":2399}],[{"v":2398}],[{"c":2400},{"check":"none","timeout":2000,"optional":true,"wv":2398}],[{"cc":2401},{"negated":true,"cc":2402}],{}],[1,"tarteaucitron deny",2,"",22,[2403],[{"e":2403}],[{"v":2404}],[{"wait":500},{"k":2404}],[{"eval":"EVAL_TARTEAUCITRON_2"}],{}],[1,"tarteaucitron.js",2,"",22,[2403],[{"e":2403}],[{"v":2405},{"negated":true,"e":2404}],[{"if":{"e":2406},"then":[{"all":true,"optional":true,"k":2407},{"k":2405}],"else":[{"k":2408},{"c":2409},{"k":2410}]}],[{"eval":"EVAL_TARTEAUCITRON_2"}],{}],[1,"taunton",2,"",22,[2411],[{"e":2411}],[{"e":2412}],[{"optional":true,"all":true,"k":2413},{"k":2414}],[{"cc":2415}],{}],[1,"tccCmpAlert",2,"",22,[2416],[{"e":2416}],[{"v":2416}],[{"c":2417}],[],{}],[1,"Tealium",2,"",22,[2418],[{"e":2419},{"eval":"EVAL_TEALIUM_0"}],[{"check":"any","v":2419},{"eval":"EVAL_TEALIUM_NO_DECISION"}],[{"eval":"EVAL_TEALIUM_1"},{"eval":"EVAL_TEALIUM_DONOTSELL"},{"if":{"e":2420},"then":[{"c":2420}],"else":[{"h":2421},{"timeout":1000,"optional":true,"c":2422}]}],[{"eval":"EVAL_TEALIUM_3"},{"eval":"EVAL_TEALIUM_DONOTSELL_CHECK"},{"check":"none","v":2423}],{}],[1,"tempest-cookie-notice",1,"",22,[2424],[{"e":2425}],[{"v":2424}],[{"h":2424}],[],{}],[1,"Termly",2,"",22,[2426],[{"e":2426}],[{"v":2427}],[{"if":{"e":2428},"then":[{"k":2428}],"else":[{"c":2429},{"timeout":700,"w":2430},{"if":{"e":2430},"then":[{"k":2430}],"else":[{"all":true,"c":2431},{"c":2432}]}]}],[],{}],[1,"termsfeed",2,"",22,[2433,2434,2435],[{"e":2436}],[{"v":2436}],[{"if":{"e":2437},"then":[{"c":2437}],"else":[{"c":2438},{"w":2439},{"all":true,"optional":true,"k":2440},{"k":2441}]}],[],{}],[1,"termsfeed3",2,"",22,[2442],[{"e":2443}],[{"v":2443}],[{"if":{"e":2444},"then":[{"k":2444},{"wv":2445},{"c":2445}],"else":[{"h":2442}]}],[],{}],[1,"Test page CMP",2,"",22,[2446],[{"e":2447}],[{"v":2447}],[{"w":2446},{"eval":"EVAL_TESTCMP_STEP"},{"k":2446}],[{"eval":"EVAL_TESTCMP_0"}],{}],[1,"Test page cosmetic CMP",1,"",22,[2448],[{"e":2449}],[{"v":2449}],[{"h":2449}],[{"wait":500},{"eval":"EVAL_TESTCMP_COSMETIC_0"}],{}],[1,"texas-instruments",2,"",22,[2450],[{"e":2451}],[{"v":2452}],[{"k":2453},{"wv":2454},{"if":{"e":2455},"then":[{"all":true,"k":2455}]},{"c":2456}],[{"cc":2457}],{}],[1,"tna-cookie-banner",2,"",22,[2458],[{"e":2459}],[{"v":2460}],[{"c":2460},{"timeout":1000,"optional":true,"c":2461}],[{"cc":2462},{"cc":2463}],{}],[1,"toyota",0,"",10,[2464],[{"e":2465}],[{"v":2466}],[{"timeout":5000,"w":2467},{"c":2468},{"wv":2469},{"if":{"e":2470},"then":[{"timeout":2000,"optional":true,"w":2471}]},{"all":true,"optional":true,"k":2472},{"c":2469}],[{"cc":2473}],{}],[1,"tplink",0,"",22,[2474,2475],[{"e":2476}],[{"any":[{"v":2477},{"v":2478},{"v":2479}]}],[{"if":{"v":2478},"then":[{"k":2478}]},{"if":{"v":2480},"then":[{"k":2480}]},{"if":{"e":2481},"then":[{"wv":2482},{"c":2483}],"else":[{"wv":2484},{"if":{"e":2485},"then":[{"c":2485}],"else":[{"all":true,"optional":true,"k":2486},{"c":2487}]}]}],[{"cc":2488},{"negated":true,"cc":2489}],{}],[1,"tracsis-delay-repay",0,"",22,[2490],[{"e":2491}],[{"v":2491}],[{"retry":2,"c":2492}],[{"cc":2493}],{}],[1,"trader-joes-com",1,"",22,[2494],[{"e":2494}],[{"v":2494}],[{"h":2494}],[],{}],[2,"transcend",1,"",22,[2495],[{"e":2495}],[{"v":2495}],[{"setStyle":"display: none !important; z-index: -1 !important; pointer-events: none !important;","selector":"#transcend-consent-manager"}],[],{}],[1,"travix",0,"",10,[],[{"e":2496}],[{"v":2496}],[{"c":2497}],[{"cc":2498}],{}],[1,"tri-table",2,"",22,[],[{"e":2499}],[{"v":2499}],[{"retry":2,"retryInterval":500,"c":2500},{"if":{"e":2501},"then":[{"k":2501}],"else":[{"optional":true,"k":2500}]},{"check":"none","wv":2499}],[{"any":[{"cc":2502},{"cc":2503}]}],{}],[1,"trillian",2,"",22,[2504],[{"e":2505}],[{"v":2504}],[{"c":2505}],[{"cc":2506}],{}],[1,"truendo",2,"",22,[2507],[{"e":2507}],[{"v":2507}],[{"if":{"e":2508},"then":[{"k":2509}],"else":[{"k":2510}]},{"timeout":2000,"optional":true,"wv":2511},{"if":{"v":2511},"then":[{"k":2511}]}],[{"cc":656}],{}],[1,"truevault-polaris",0,"",22,[],[{"exists":["#polaris-css-lockdown-container","#polaris-consent-widgets .polaris-consent-widget"]}],[{"visible":["#polaris-css-lockdown-container","#polaris-consent-widgets .polaris-consent-widget"]}],[{"if":{"exists":["#polaris-css-lockdown-container",".polaris-consent-widget__actions button:nth-child(2):not(:last-child)"]},"then":[{"click":["#polaris-css-lockdown-container",".polaris-consent-widget__actions button:nth-child(2):not(:last-child)"]}],"else":[{"click":["#polaris-css-lockdown-container",".polaris-consent-widget__actions button:first-child"]},{"waitFor":["#polaris-css-lockdown-container",".polaris-preferences-widget__save_button"],"timeout":2000},{"click":["#polaris-css-lockdown-container",".polaris-preferences-widget input[type=checkbox]:checked:not([disabled])"],"all":true,"optional":true},{"click":["#polaris-css-lockdown-container",".polaris-preferences-widget input[type=checkbox]:checked:not([disabled])"],"all":true,"optional":true},{"click":["#polaris-css-lockdown-container",".polaris-preferences-widget__save_button"]}]}],[{"waitForVisible":["#polaris-css-lockdown-container","#polaris-consent-widgets .polaris-consent-widget"],"check":"none","timeout":2000},{"cc":2512}],{}],[1,"trust360",2,"",22,[2513],[{"e":2513}],[{"v":2513}],[{"c":2514}],[{"cc":2515}],{}],[1,"TrustArc-newcm",2,"",22,[2516],[{"exists":[".truste_popframe.trustarc_newcm_container","a.required, a.call, button.required, button.call"]}],[{"visible":[".truste_popframe.trustarc_newcm_container","a.required, a.call, button.required, button.call"],"check":"any"}],[{"waitForThenClick":[".truste_popframe.trustarc_newcm_container","a.required, button.required"]}],[{"cc":2517},{"negated":true,"cc":2518}],{}],[1,"trustcommander",2,"",22,[2519],[{"e":2520},{"eval":"EVAL_TRUSTCOMMANDER_BANNER_SHOWN"}],[{"check":"any","v":2520}],[{"eval":"EVAL_TRUSTCOMMANDER_OPTOUT"},{"check":"none","timeout":2000,"wv":2520}],[],{}],[1,"truyo",2,"",22,[2521],[{"e":2522}],[{"v":2521}],[{"k":2523}],[],{}],[1,"trybe",0,"",22,[2524],[{"e":2524}],[{"v":2525}],[{"c":2526},{"w":2527},{"optional":true,"k":2528},{"optional":true,"k":2529},{"c":2530}],[{"wait":500},{"cc":2531}],{}],[1,"tti-cookie-popup",2,"",22,[],[{"e":2532}],[{"v":2532}],[{"if":{"v":2533},"then":[{"k":2533}],"else":[{"k":2532},{"timeout":10000,"wv":2534},{"if":{"v":2535},"then":[{"k":2535}],"else":[{"all":true,"optional":true,"k":2536},{"c":2537}]}]},{"timeout":10000,"check":"none","wv":2532}],[{"cc":2538}],{}],[1,"tuki-cookieterms",2,"",22,[2539],[{"e":2540}],[{"v":2541}],[{"if":{"e":2542},"then":[{"k":2542},{"wv":2543},{"all":true,"optional":true,"k":2544},{"k":2545}],"else":[{"c":2546}]}],[{"cc":2547}],{}],[1,"tumblr-custom-domain-gdpr-banner",1,"",22,[2548],[{"e":2548}],[{"v":2548}],[{"h":2548}],[{"check":"none","v":2548}],{}],[1,"tv2reg-cookie-notice",2,"",22,[2549],[{"e":2550},{"e":2551}],[{"check":"any","v":2551}],[{"c":2551},{"check":"none","timeout":2000,"optional":true,"wv":2551}],[{"cc":2552}],{}],[1,"twcc",0,"",10,[2553],[{"e":2554}],[{"v":2554}],[{"c":2555}],[{"cc":2556}],{}],[1,"txxx-network",0,"",22,[],[{"e":2557}],[{"v":2557}],[{"c":2557}],[{"check":"none","v":2557}],{}],[1,"typo3-cookieconsent",2,"",22,[2558],[{"e":2559}],[{"v":2558}],[{"c":2559}],[{"cc":2560}],{}],[1,"tyreseeker",0,"",22,[],[{"e":2561}],[{"v":2562}],[{"c":2563},{"wv":2564},{"wait":500},{"all":true,"optional":true,"k":2565},{"k":2564},{"check":"none","wv":2566}],[],{}],[1,"u-cookie-consent",2,"",22,[2567],[{"e":2568}],[{"v":2568}],[{"c":2568}],[{"check":"none","timeout":2000,"wv":2568}],{}],[1,"ubuntu.com",2,"",22,[2569],[{"any":[{"e":2570},{"e":2571}]}],[{"any":[{"v":2572},{"v":2571}]}],[{"any":[{"c":2573},{"c":2574}]},{"optional":true,"all":true,"timeout":500,"c":2575},{"any":[{"c":2576},{"c":2577}]}],[{"cc":2578}],{}],[1,"ucookie",0,"",22,[2579],[{"e":2579}],[{"v":2579}],[{"retry":5,"retryInterval":500,"c":2580},{"check":"none","timeout":5000,"wv":2579}],[{"check":"none","v":2579}],{}],[1,"uft-cookie-notice",2,"",22,[2581],[{"e":2582}],[{"v":2581}],[{"k":2582},{"c":2583},{"check":"none","wv":2581}],[{"wait":1000},{"cc":2584}],{"intermediate":false}],[1,"UK Cookie Consent",1,"",22,[2585],[{"e":2585}],[{"e":2586}],[{"h":2585}],[{"negated":true,"cc":2587}],{}],[1,"uk-parliament",2,"",22,[2588,2589],[{"e":2590}],[{"v":2591}],[{"c":2590},{"optional":true,"h":2589}],[{"cc":2592}],{}],[1,"umcg",2,"",22,[2593],[{"e":2594}],[{"v":2595}],[{"all":true,"optional":true,"k":2596},{"c":2597}],[],{}],[1,"uned-barbastro",2,"",22,[2598],[{"e":2598},{"e":2599}],[{"v":2598}],[{"c":2600},{"wv":2601},{"if":{"e":2602},"then":[{"k":2602}]},{"k":2601},{"check":"none","timeout":2000,"optional":true,"wv":2598}],[{"cc":2603},{"negated":true,"cc":2604}],{}],[1,"unicity",2,"",22,[2605],[{"e":2606}],[{"v":2607}],[{"if":{"e":2608},"then":[{"k":2608}],"else":[{"k":2609},{"wv":2610},{"all":true,"optional":true,"k":2611},{"k":2612}]},{"check":"none","timeout":2000,"optional":true,"wv":2605}],[{"cc":2613}],{}],[1,"united-online",2,"",22,[2614,2615],[{"e":2616}],[{"any":[{"check":"any","v":2617},{"e":2618}]}],[{"if":{"check":"any","v":2619},"then":[{"c":2620}]},{"if":{"v":2621},"then":[{"h":2621}]},{"if":{"e":2618},"then":[{"k":2622}]}],[{"cc":2623}],{}],[1,"up-cookie-consent",2,"",22,[2624],[{"e":2624}],[{"v":2624}],[{"if":{"e":2625},"then":[{"c":2625}],"else":[{"c":2626},{"c":2627}]},{"check":"none","timeout":10000,"wv":2628}],[{"cc":2629},{"cc":2630}],{}],[1,"usercentrics-api",2,"",22,[],[{"e":2631}],[{"eval":"EVAL_USERCENTRICS_API_0"},{"if":{"e":2632},"then":[{"timeout":2000,"wv":2632}],"else":[{"exists":["#usercentrics-root","[data-testid=uc-container]"]},{"timeout":2000,"wv":2633}]}],[{"if":{"exists":["#usercentrics-root","[data-testid=uc-deny-all-button]"]},"then":[{"click":["#usercentrics-root","[data-testid=uc-deny-all-button]"]}],"else":[{"if":{"exists":["#usercentrics-cmp-ui","[data-action-type=deny]"]},"then":[{"click":["#usercentrics-cmp-ui","[data-action-type=deny]"]}],"else":[{"eval":"EVAL_USERCENTRICS_API_1"},{"eval":"EVAL_USERCENTRICS_API_2"}]}]},{"removeClass":"overflowHidden","selector":"body","optional":true}],[{"eval":"EVAL_USERCENTRICS_API_6"}],{}],[1,"uw-madison-cookieconsent",1,"",22,[2634],[{"e":2635}],[{"v":2634}],[{"h":2636}],[],{}],[1,"vdg-cookies",2,"",22,[2637],[{"e":2637}],[{"v":2637}],[{"c":2638},{"c":2639},{"check":"none","wv":2637}],[{"cc":2640}],{}],[1,"vendic-cookiebar",0,"",22,[2641,2642],[{"e":2643}],[{"v":2644}],[{"c":2643}],[{"check":"none","timeout":3000,"wv":2644}],{}],[1,"vergelijkgroep",0,"",10,[2645],[{"e":2646}],[{"v":2647}],[{"c":2648}],[{"cc":2649}],{}],[1,"visualreality",2,"",22,[],[{"e":2650},{"e":2651}],[{"v":2652}],[{"c":2652},{"wv":2653},{"all":true,"optional":true,"k":2654},{"k":2653}],[],{}],[1,"vivenu",2,"",22,[],[{"e":2655}],[{"v":2655}],[{"c":2656}],[{"check":"none","v":2655}],{}],[1,"vivo-vcm",2,"",22,[2657,2658],[{"e":2659}],[{"v":2657}],[{"if":{"e":2660},"then":[{"c":2660}],"else":[{"c":2661}]}],[{"check":"none","timeout":1000,"wv":2657}],{}],[1,"vortex-consent",2,"",22,[2662,2663],[{"e":2664}],[{"v":2664}],[{"c":2664}],[{"cc":2665},{"negated":true,"cc":2666}],{}],[1,"vrg-bottom-cookies",2,"",22,[2667],[{"e":2668}],[{"v":2667}],[{"c":2669},{"timeout":10000,"wv":2670},{"if":{"e":2671},"then":[{"all":true,"k":2671}]},{"retry":2,"retryInterval":1000,"c":2670}],[{"check":"none","timeout":5000,"wv":2667}],{}],[1,"vue-cookie-accept-decline",0,"",10,[2672,2673],[{"e":2674}],[{"v":2675}],[{"if":{"e":2676},"then":[{"c":2676}],"else":[{"h":2675}]}],[],{}],[1,"vue-cookie-law",0,"",10,[2677],[{"e":2678}],[{"v":2677}],[{"if":{"e":2679},"then":[{"c":2679}],"else":[{"h":2677}]}],[],{}],[1,"waplog",2,"",22,[2680],[{"e":2681}],[{"v":2680}],[{"c":2681}],[{"cc":2682}],{}],[1,"warning-cookie-notice",1,"",22,[2683],[{"e":2684}],[{"v":2683}],[{"h":2683}],[],{}],[1,"watchfinder",0,"",22,[2685],[{"e":2686},{"e":2687}],[{"v":2686}],[{"c":2686},{"wv":2687},{"all":true,"optional":true,"k":2688},{"c":2689}],[{"cc":2690},{"cc":2691}],{}],[1,"wbd-consent-modal",2,"",22,[],[{"e":2692},{"e":2693}],[{"v":2694}],[{"if":{"e":2695},"then":[{"k":2693}],"else":[{"k":2693},{"c":2696}]},{"check":"none","timeout":5000,"optional":true,"wv":2697}],[{"cc":2698}],{}],[3,"wbd-legal-terms",1,"",22,[],[{"e":2699},{"negated":true,"e":2700}],[{"check":"any","v":2701}],[{"if":{"e":2702},"then":[{"eval":"EVAL_WBD_LTP_CLOSE"},{"removeClass":"is-NoScroll","selector":"body","optional":true}],"else":[{"h":2703},{"stylesheet":"body:has([id=\"id/ltp\"]) { overflow: auto !important; }","stylesheetId":"wbd-legal-terms-scroll-unlock"}]}],[],{}],[1,"webflow",2,"",22,[2704],[{"any":[{"v":2704},{"e":2705}]}],[{"v":2704},{"v":2706}],[{"if":{"e":2707},"then":[{"wait":500},{"c":2707}],"else":[{"h":2708}]}],[{"cc":2709}],{}],[1,"weblegal",2,"",22,[2710,2711],[{"e":2712}],[{"v":2710},{"e":2713}],[{"c":2712}],[{"cc":2714}],{}],[1,"weblication",2,"",22,[2715],[{"e":2716}],[{"v":2715}],[{"if":{"e":2717},"then":[{"k":2718}]},{"if":{"e":2719},"then":[{"k":2720}]},{"c":2721}],[{"cc":2722}],{}],[1,"websale",2,"",22,[],[{"e":2723},{"e":2724}],[{"check":"any","v":2725}],[{"all":true,"optional":true,"k":2726},{"all":true,"optional":true,"k":2727},{"if":{"e":2728},"then":[{"retry":3,"retryInterval":500,"c":2728}],"else":[{"c":2729}]}],[{"cc":2730}],{}],[1,"webtoffee-cookie-consent",2,"",22,[2731],[{"e":2732}],[{"v":2732}],[{"if":{"e":2733},"then":[{"c":2733}],"else":[{"if":{"e":2734},"then":[{"c":2734},{"wv":2735},{"optional":true,"k":2736},{"c":2737}],"else":[{"c":2738},{"wv":2739},{"all":true,"optional":true,"k":2740},{"c":2739}]}]}],[{"cc":2741}],{}],[1,"whitecube-cookie-consent",2,"",22,[],[{"e":2742}],[{"v":2743}],[{"if":{"v":2744},"then":[{"retry":5,"retryInterval":1000,"c":2744}],"else":[{"c":2745},{"wv":2746},{"all":true,"optional":true,"k":2747},{"retry":10,"retryInterval":1000,"c":2746}]},{"check":"none","timeout":5000,"wv":2743}],[{"timeout":2000,"check":"none","wv":2743}],{}],[1,"whitepages-gpc-banner",2,"",22,[2748],[{"e":2749}],[{"v":2748}],[{"c":2749}],[{"check":"none","v":2748}],{}],[1,"wiki.gg",1,"",22,[2750],[{"v":2750}],[{"v":2750}],[{"h":2750}],[],{}],[1,"wimc-gtm-consent",2,"",22,[2751],[{"e":2751}],[{"v":2752}],[{"if":{"e":2753},"then":[{"c":2753}],"else":[{"c":2754},{"timeout":2000,"wv":2755},{"all":true,"optional":true,"k":2756},{"c":2757}]},{"check":"none","timeout":2000,"wv":2752}],[{"cc":2758},{"cc":2759}],{}],[1,"wirtualna-polska",2,"",22,[2760],[{"exists":["div[role=dialog][aria-modal=true][aria-label*='WP']","xpath/.//button[normalize-space(.)='Ustawienia zaawansowane' or normalize-space(.)='Advanced settings' or normalize-space(.)='Erweiterte einstellungen' or normalize-space(.)='Pokročilá nastavení' or normalize-space(.)='Rozšírené nastavenia' or normalize-space(.)='Išplėstiniai nustatymai']"]}],[{"v":2760}],[{"waitForThenClick":["div[role=dialog][aria-modal=true][aria-label*='WP']","xpath/.//button[normalize-space(.)='Ustawienia zaawansowane' or normalize-space(.)='Advanced settings' or normalize-space(.)='Erweiterte einstellungen' or normalize-space(.)='Pokročilá nastavení' or normalize-space(.)='Rozšírené nastavenia' or normalize-space(.)='Išplėstiniai nustatymai']"]},{"waitForThenClick":["div[role=dialog][aria-modal=true][aria-label*='WP']","xpath/.//button[normalize-space(.)='Zapisz' or normalize-space(.)='Save' or normalize-space(.)='Speichern' or normalize-space(.)='Uložit' or normalize-space(.)='Uložiť' or normalize-space(.)='Išsaugoti']"]},{"check":"none","timeout":5000,"optional":true,"wv":2760}],[],{}],[1,"wix",0,"",22,[],[{"e":2761}],[{"v":2761}],[{"if":{"e":2762},"then":[{"wait":1000},{"if":{"e":2763},"then":[{"k":2763}],"else":[{"k":2764},{"wv":2765},{"all":true,"optional":true,"k":2766},{"k":2765}]},{"any":[{"check":"none","timeout":2000,"wv":2762},{"h":2762}]}],"else":[{"if":{"e":2767},"then":[{"k":2767}],"else":[{"h":2768}]}]}],[],{}],[1,"woo-commerce-com",2,"",22,[2769],[{"e":2769}],[{"v":2769}],[{"if":{"e":2770},"then":[{"c":2771}],"else":[{"c":2772},{"wv":2773},{"all":true,"optional":true,"k":2774},{"c":2775}]}],[{"cc":2776}],{}],[1,"wordpress-wordads",2,"",22,[2777],[{"exists":["#cmp-app-container iframe",".cmp__notice, .cmp__dialog"]}],[{"visible":["#cmp-app-container iframe",".cmp__notice, .cmp__dialog"],"check":"any"}],[{"if":{"exists":["#cmp-app-container iframe",".cmp__notice-buttons .is-secondary"]},"then":[{"click":["#cmp-app-container iframe",".cmp__notice-buttons .is-secondary"]}]},{"waitForThenClick":["#cmp-app-container iframe",".cmp__dialog-footer-buttons .is-secondary"],"timeout":5000}],[{"check":"none","timeout":3000,"wv":2778}],{}],[1,"workday",2,"",22,[2779],[{"e":2780}],[{"v":2779}],[{"c":2780}],[{"cc":2781}],{}],[1,"worldbank",2,"",22,[2782,2783],[{"e":2784}],[{"v":2785}],[{"c":2786}],[{"cc":2787}],{}],[1,"WP Cookie Notice for GDPR",2,"",22,[2788],[{"v":2788}],[{"v":2788}],[{"c":2789}],[{"cc":2790}],{}],[1,"WP DSGVO Tools",2,"",22,[2791],[{"e":2792}],[{"check":"any","v":2792}],[{"if":{"e":2793},"then":[{"c":2793}],"else":[{"c":2794}]}],[{"cc":2795}],{}],[1,"wpcc",1,"",22,[2796],[{"e":2796}],[{"e":2797}],[{"h":2796}],[],{}],[1,"WPConsent",2,"",22,[2798],[{"e":2799}],[{"visible":["#wpconsent-container","#wpconsent-banner-holder.wpconsent-banner-visible"]}],[{"waitForThenClick":["#wpconsent-container","#wpconsent-banner-holder .wpconsent-cancel-all"]}],[{"cc":2800}],{}],[1,"wuerth",2,"",22,[2801,2802],[{"e":2803},{"e":2804}],[{"v":2803}],[{"if":{"v":2805},"then":[{"k":2805}],"else":[{"c":2804},{"timeout":2000,"wv":2806},{"all":true,"optional":true,"k":2807},{"k":2806}]}],[{"cc":1822}],{}],[1,"x28-privacy-settings",0,"",22,[],[{"e":2808}],[{"v":2808}],[{"all":true,"optional":true,"k":2809},{"retry":3,"retryInterval":1000,"c":2808}],[{"cc":2810}],{}],[1,"xenforo-cookie-consent",2,"",22,[2811],[{"e":2812}],[{"v":2813}],[{"if":{"e":2814},"then":[{"k":2814}],"else":[{"timeout":2000,"retry":10,"retryInterval":500,"c":2815},{"timeout":2000,"wv":2816},{"all":true,"optional":true,"k":2817},{"k":2816}]}],[{"timeout":2000,"check":"none","wv":2811},{"cc":2818}],{}],[1,"xgroovy",1,"",22,[2819],[{"e":2820}],[{"v":2820}],[{"h":2819}],[],{}],[1,"xnxx-com",1,"",22,[2821],[{"any":[{"e":2821},{"e":2822}]}],[{"any":[{"v":2821},{"v":2823}]}],[{"if":{"v":2823},"then":[{"c":2824}],"else":[{"h":2821}]}],[],{}],[1,"yandex",2,"",22,[],[{"e":2825}],[{"v":2825}],[{"c":2825}],[{"timeout":2000,"check":"none","wv":2825}],{}],[1,"yle-consent-sdk",2,"",22,[2826],[{"e":2827}],[{"v":2826}],[{"c":2827},{"timeout":2000,"check":"none","wv":2826}],[],{}],[1,"youtube-desktop",2,"",22,[2828,2829],[{"e":2830},{"e":2831}],[{"v":2830}],[{"c":2832},{"wait":500}],[{"wait":500},{"cc":1316}],{}],[1,"youtube-mobile",2,"",22,[2833],[{"e":2834}],[{"v":2834}],[{"wait":500},{"c":2835},{"wait":500}],[{"wait":500},{"cc":1316}],{}],[1,"zoho",0,"",22,[2836],[{"e":2837}],[{"v":2836}],[{"if":{"v":2838},"then":[{"k":2838}],"else":[{"k":2839},{"wv":2840},{"all":true,"optional":true,"k":2841},{"k":2840}]},{"check":"none","timeout":2000,"wv":2836}],[{"eval":"EVAL_ZOHO_TEST"}],{}],[1,"zorginstituut-cookiewarning",0,"",22,[2842],[{"e":2843}],[{"v":2843}],[{"c":2843}],[{"check":"none","timeout":2000,"wv":2844}],{}],[1,"zurich-cookies-notification-banner",0,"",10,[2845],[{"e":2846}],[{"v":2847}],[{"c":2846}],[{"cc":2848}],{}],[1,"sicredi",2,"",11,[2849],[{"e":2850}],[{"v":2851}],[{"c":2852},{"c":2853}],[],{}],[1,"auto_CA_epihunter.eu_hd4",0,"^https?://(www\\.)?combell\\.com/",1,[],[{"e":2854}],[{"v":2854}],[{"wait":500},{"c":2854}],[{"timeout":1000,"check":"none","wv":2854}],{}],[1,"auto_CA_nationalarchives.gov.uk_rx0",0,"^https?://(www\\.)?webarchive\\.nationalarchives\\.gov\\.uk/",1,[],[{"e":2855}],[{"v":2855}],[{"wait":500},{"c":2855}],[{"timeout":1000,"check":"none","wv":2855}],{}],[1,"auto_CH_swisscare.com_arx",0,"^https?://(www\\.)?swisscare\\.com/",1,[],[{"e":2856}],[{"v":2856}],[{"wait":500},{"c":2856}],[{"timeout":1000,"check":"none","wv":2856}],{}],[1,"auto_DE_huss-licht-ton.de_jj0",0,"^https?://(www\\.)?huss-licht-ton\\.de/",1,[],[{"e":2857}],[{"v":2857}],[{"wait":500},{"c":2857}],[{"timeout":1000,"check":"none","wv":2857}],{}],[1,"auto_DE_modellbau-berlinski.de_8vm",0,"^https?://(www\\.)?modellbau-berlinski\\.de/",1,[],[{"e":2858}],[{"v":2858}],[{"wait":500},{"c":2858}],[{"timeout":1000,"check":"none","wv":2858}],{}],[1,"auto_GB_investing.thisismoney.co.uk_0",0,"^https?://(www\\.)?thisismoney\\.co\\.uk/",1,[],[{"e":2859}],[{"v":2859}],[{"c":2859}],[],{}],[1,"auto_NL_flitsmeister.nl_ws8",0,"^https?://(www\\.)?cookies\\.flitsmeister\\.com/",1,[],[{"e":2860}],[{"v":2860}],[{"wait":500},{"c":2860}],[{"timeout":1000,"check":"none","wv":2860}],{}],[1,"bmedonline.es",0,"^https?://(www\\.)?bmedonline\\.es/",11,[2861],[{"e":2862}],[{"v":2861}],[{"c":2863}],[{"wait":500},{"cc":2864}],{}],[1,"dropbox",2,"^https://www\\.dropbox\\.com/",1,[],[{"e":2865}],[{"v":2865},{"eval":"EVAL_IFRAME_SHOWN"}],[{"c":2865},{"wait":1000},{"if":{"v":2865},"then":[{"k":2865}]}],[],{}],[1,"ecoprivacy",2,"^https://ecoprivacy\\.ecocerved\\.it/",1,[],[{"e":2866}],[{"v":2866}],[{"wv":2867},{"wait":500},{"k":2866}],[],{}],[1,"fca-cookielaw",2,"^https://cookielaw\\.emea\\.fcagroup\\.com/",1,[],[{"e":2868}],[{"v":2868},{"eval":"EVAL_IFRAME_SHOWN"}],[{"c":2868}],[],{}],[1,"figma",2,"^https://([a-z0-9-]+\\.)*figma\\.com/",11,[2869,2870],[{"e":2871}],[{"v":2872}],[{"c":2873}],[{"cc":2874},{"cc":2875}],{}],[1,"gmx-permission",2,"^https://plus\\.gmx\\.com/lt(?:[?#]|$)",1,[2876],[{"e":2876}],[{"v":2877}],[{"if":{"e":2878},"then":[{"c":2878}],"else":[{"if":{"e":2879},"then":[{"c":2879},{"wv":2880},{"c":2880}],"else":[{"c":2880}]}]}],[{"cc":2881}],{}],[1,"nojazz",2,"^https://nojazz\\.eu/",1,[],[{"e":2882}],[{"v":2882}],[{"if":{"v":2883},"then":[{"k":2883}],"else":[{"k":2882},{"w":2884},{"all":true,"optional":true,"k":2885},{"c":2886}]}],[],{}],[1,"pdf24",2,"^https://consent\\.pdf24\\.org/",1,[],[{"e":2887}],[{"v":2888}],[{"if":{"v":2889},"then":[{"k":2889}],"else":[{"k":2887},{"wv":2890},{"c":2891}]}],[],{}],[1,"truecaller",2,"^https://cookies\\.truecaller\\.com/consent/",1,[],[{"e":2892}],[{"v":2893}],[{"c":2893}],[],{}],[1,"tumblr-com",2,"^https://(www\\.)?tumblr\\.com/",21,[2777],[{"e":2777}],[{"check":"any","v":2777}],[{"waitForThenClick":["#cmp-app-container iframe",".cmp-components-button.is-secondary"],"timeout":5000}],[],{}],[1,"web.de",2,"^https://([a-z]*\\.)?web\\.de/|^https://([a-z]*\\.)?gmx\\.net/",1,[],[{"e":2894},{"e":2895}],[{"v":2895}],[{"c":2895}],[],{}],[1,"widiba",0,"^https?://(www\\.)?widiba\\.it/",11,[2896],[{"e":2897}],[{"v":2896}],[{"c":2898}],[{"check":"none","timeout":2000,"wv":2896}],{}],[1,"1pmobile.com",2,"^https?://(\\w+\\.)?1pmobile\\.com/",22,[714],[{"e":2899}],[{"v":2900}],[{"if":{"e":2901},"then":[{"all":true,"optional":true,"k":2902},{"c":2903}],"else":[{"c":2904}]}],[],{}],[1,"aa-cookie-banner",2,"^https://(www\\.)?(envoyair|psaairlines)\\.com/",22,[2905],[{"exists":["adc-cookie-banner","#cookie-banner"]}],[{"visible":["adc-cookie-banner","#cookie-banner"]}],[{"waitForThenClick":["adc-cookie-banner","#toast-dismiss-button"]}],[{"cc":2906}],{}],[1,"abcacupuncture1",2,"^https?://(www\\.)?abcacupuncture1\\.com/",22,[915],[{"any":[{"e":916},{"e":1248}]}],[{"any":[{"v":916},{"v":2387}]}],[{"if":{"v":917},"then":[{"k":917}]},{"timeout":4000,"optional":true,"wv":2387},{"if":{"v":2387},"then":[{"k":1250},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]},{"if":{"v":917},"then":[{"c":917}]}],[{"cc":929}],{}],[1,"abetterrouteplanner",2,"^https?://(www\\.)?abetterrouteplanner\\.com/",22,[],[{"e":2907}],[{"v":2907}],[{"c":2907}],[{"negated":true,"e":2907}],{}],[1,"accurx",2,"^https://(accurx\\.nhs\\.uk|patient\\.accurx\\.com)/",22,[2908],[{"e":2909}],[{"v":2909}],[{"c":2910}],[{"check":"none","timeout":2000,"wv":2909}],{}],[1,"aceodds.com",2,"^https?://(www\\.)?aceodds\\.com/",22,[340],[{"e":2911}],[{"v":340}],[{"retry":10,"retryInterval":500,"c":2912},{"check":"none","wv":340}],[{"cc":2913}],{}],[1,"adblockplus",0,"^https?://(\\w+\\.)?adblockplus\\.org/",10,[975,2914],[{"e":2915}],[{"check":"any","v":2915}],[{"if":{"v":2916},"then":[{"c":2916},{"wv":2917},{"if":{"e":2918},"then":[{"k":2919}]},{"k":2917}],"else":[{"c":2920},{"wv":2921},{"if":{"e":2922},"then":[{"k":2923}]},{"k":2921}]}],[{"cc":2924}],{}],[1,"adeac-jp",1,"^https?://(www\\.)?adeac\\.jp/",22,[2925],[{"e":2926}],[{"v":2925}],[{"h":2925}],[],{}],[1,"adultfriendfinder",2,"^https://(www\\.)?adultfriendfinder\\.com/",22,[2927],[{"e":2928}],[{"v":2928}],[{"c":2929}],[{"eval":"EVAL_ADULTFRIENDFINDER_TEST"}],{}],[1,"aemet",1,"^https?://(www\\.)?aemet\\.es/",22,[2930],[{"e":2931}],[{"v":2930}],[{"h":2930}],[{"check":"none","v":2930}],{}],[1,"aeolservice",2,"^https?://cloud\\.aeolservice\\.es/",22,[],[{"e":2932}],[{"v":2933}],[{"c":2933},{"wv":2934},{"all":true,"optional":true,"k":2935},{"c":2936}],[],{}],[1,"agenziaentrate-geoportale",1,"^https?://geoportale\\.cartografia\\.agenziaentrate\\.gov\\.it/",22,[975],[{"e":2937}],[{"v":975}],[{"h":975}],[{"check":"none","v":975}],{}],[1,"airbnb",2,"^https?://(www\\.)?airbnb\\.[a-z.]+/",22,[2938],[{"e":2939}],[{"v":2939}],[{"retry":5,"retryInterval":500,"c":2939}],[{"timeout":1000,"check":"none","wv":2939}],{}],[1,"aliasdmc",2,"^https?://([\\w-]+\\.)?aliasdmc\\.fr/",22,[2940,2941],[{"e":2940}],[{"v":2940}],[{"c":2942},{"wv":2943},{"all":true,"k":2943},{"c":2944},{"check":"none","wv":2940}],[{"cc":2945}],{}],[1,"aliexpress",2,"^https://([a-z]*\\.)?aliexpress\\.com/",22,[2946],[{"e":2947}],[{"check":"any","v":2947}],[{"if":{"e":2948},"then":[{"c":2949}],"else":[{"if":{"e":2950},"then":[{"if":{"e":2951},"then":[{"c":2952}],"else":[{"c":2953},{"timeout":5000,"c":2954}]}],"else":[{"if":{"e":2955},"then":[{"c":2956}],"else":[{"c":2957},{"timeout":5000,"wv":2958},{"c":2959}]}]}]}],[],{}],[1,"allabout-japan",2,"^https?://(\\w+\\.)?allabout-japan\\.com/",22,[2960],[{"e":2961}],[{"v":2961}],[{"h":2960},{"timeout":8000,"optional":true,"wv":2387},{"if":{"v":2387},"then":[{"k":1250},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[],{}],[1,"allwyn.cz",2,"^https?://(\\w+\\.)?allwyn\\.cz/",22,[2962],[{"e":2963}],[{"v":2963}],[{"c":2963},{"check":"none","timeout":2000,"wv":2964}],[],{}],[1,"altin.in",1,"^https?://(\\w+\\.)?altin\\.in/",22,[2965],[{"e":2966}],[{"v":2965}],[{"h":2965}],[{"check":"none","v":2965}],{}],[1,"amazon-music",2,"^https?://music\\.amazon\\.[a-z.]+/",22,[2967],[{"e":2968}],[{"v":2969}],[{"waitForThenClick":["#bannerFooter music-button[variant=outline]","button"]}],[{"check":"none","timeout":2000,"wv":2969}],{}],[1,"amazon-pay",2,"^https?://pay\\.amazon\\.",22,[2970],[{"e":2971}],[{"v":2970}],[{"k":2971}],[{"cc":2972}],{}],[1,"amazonforum",2,"^https?://(\\w+\\.)?amazonforum\\.com/",10,[],[{"exists":["c-cookie-consent",".cookiecon-footer-container-fixed button.cookie_reject_btn"]}],[{"visible":["c-cookie-consent",".cookiecon-footer-container-fixed"]}],[{"waitForThenClick":["c-cookie-consent",".cookiecon-footer-container-fixed button.cookie_reject_btn"]},{"waitFor":["c-cookie-consent","section.azCookieCustomise li lightning-input","lightning-primitive-input-toggle","input"]},{"if":{"exists":["c-cookie-consent","section.azCookieCustomise li:nth-child(1) lightning-input","lightning-primitive-input-toggle","input:checked"]},"then":[{"click":["c-cookie-consent","section.azCookieCustomise li:nth-child(1) lightning-input","lightning-primitive-input-toggle","input:checked"]}]},{"if":{"exists":["c-cookie-consent","section.azCookieCustomise li:nth-child(2) lightning-input","lightning-primitive-input-toggle","input:checked"]},"then":[{"click":["c-cookie-consent","section.azCookieCustomise li:nth-child(2) lightning-input","lightning-primitive-input-toggle","input:checked"]}]},{"if":{"exists":["c-cookie-consent","section.azCookieCustomise li:nth-child(3) lightning-input","lightning-primitive-input-toggle","input:checked"]},"then":[{"click":["c-cookie-consent","section.azCookieCustomise li:nth-child(3) lightning-input","lightning-primitive-input-toggle","input:checked"]}]},{"click":["c-cookie-consent","section.azCookieCustomise footer .cookiecon-desktop-section lightning-button.focusStyleButton","button"]}],[{"waitForVisible":["c-cookie-consent",".cookiecon-footer-container-fixed"],"timeout":2000,"check":"none"}],{}],[1,"animatetimes",2,"^https?://(www\\.)?animatetimes\\.com/",22,[2973],[{"e":2973}],[{"v":2973}],[{"c":2974}],[{"check":"none","v":2973}],{}],[1,"annunci69.it",2,"^https?://(www\\.)?annunci69\\.it/",22,[2975],[{"e":2976}],[{"v":2975}],[{"c":2977},{"wv":2978},{"optional":true,"k":2979},{"k":2980},{"check":"none","wv":2975}],[{"cc":2981}],{}],[1,"aoc.com",2,"^https?://(www\\.)?aoc\\.com/",22,[2982],[{"e":2983}],[{"v":2983}],[{"c":2984}],[{"check":"none","v":2982}],{}],[1,"arbeidsplassen-nav-no",2,"^https?://arbeidsplassen\\.nav\\.no/",22,[2985],[{"e":2986}],[{"v":2985}],[{"c":2987}],[{"cc":941}],{}],[1,"arena.ai",2,"^https?://(\\w+\\.)?arena\\.ai/",22,[],[{"e":2988}],[{"v":2988}],[{"c":2989},{"wv":2990},{"all":true,"optional":true,"k":2991},{"c":2992}],[{"cc":2993}],{}],[1,"arena.pl",2,"^https?://(\\w+\\.)?arena\\.pl/",22,[],[{"e":2994}],[{"v":2994}],[{"c":2995},{"c":2996}],[{"cc":2997}],{}],[1,"aslroma1-it",2,"^https?://(\\w+\\.)?aslroma1\\.it/",22,[2998],[{"e":2999}],[{"v":2998}],[{"c":2999},{"check":"none","wv":2998}],[{"cc":3000}],{}],[1,"asrock",2,"^https?://(\\w+\\.)?asrock\\.com/",22,[],[{"e":3001}],[{"v":3002}],[{"c":3003},{"wv":3004},{"all":true,"optional":true,"k":3005},{"k":3006}],[{"cc":3007}],{}],[1,"athlinks-com",1,"^https://(www\\.)?athlinks\\.com/",22,[3008],[{"e":3008}],[{"v":3009}],[{"h":3008}],[],{}],[1,"att",2,"^https://([a-z0-9-]+\\.)*att\\.com/",22,[3010],[{"exists":["#gpc-banner-container","#declineSave"]}],[{"visible":["#gpc-banner-container","#declineSave"]}],[{"waitForThenClick":["#gpc-banner-container","#declineSave"]}],[{"wait":1000},{"cc":3011}],{}],[1,"auctionet",2,"^https?://(www\\.)?auctionet\\.(com|se)/",22,[3012],[{"e":3013}],[{"v":3013}],[{"c":3014},{"c":3015}],[{"wait":500},{"cc":3016}],{}],[1,"auto_AU_acetool.com_n0w",0,"^https?://(www\\.)?acetool\\.com/",10,[],[{"e":3017}],[{"v":3017}],[{"wait":500},{"c":3017}],[{"timeout":1000,"check":"none","wv":3017}],{}],[1,"auto_AU_aelfie.com_chb",0,"^https?://(www\\.)?aelfie\\.com/",10,[],[{"e":3018}],[{"v":3018}],[{"wait":500},{"c":3018}],[{"timeout":1000,"check":"none","wv":3018}],{}],[1,"auto_AU_cam.start.canon_3x5",0,"^https?://(www\\.)?cam\\.start\\.canon/",10,[],[{"e":3019}],[{"v":3019}],[{"wait":500},{"c":3019}],[{"timeout":1000,"check":"none","wv":3019}],{}],[1,"auto_AU_capitoltrades.com_ak9",0,"^https?://(www\\.)?capitoltrades\\.com/",10,[],[{"e":3020}],[{"v":3020}],[{"wait":500},{"c":3020}],[{"timeout":1000,"check":"none","wv":3020}],{}],[1,"auto_AU_conference-board.org_dce",0,"^https?://(www\\.)?conference-board\\.org/",10,[],[{"e":3021}],[{"v":3021}],[{"wait":500},{"c":3021}],[{"timeout":1000,"check":"none","wv":3021}],{}],[1,"auto_AU_deezer.com_tmf",0,"^https?://(www\\.)?deezer\\.com/",10,[],[{"e":3022}],[{"v":3022}],[{"wait":500},{"c":3022}],[{"timeout":1000,"check":"none","wv":3022}],{}],[1,"auto_AU_docs.portainer.io_hn5",0,"^https?://(www\\.)?docs\\.portainer\\.io/",10,[],[{"e":3023}],[{"v":3023}],[{"wait":500},{"c":3023}],[{"timeout":1000,"check":"none","wv":3023}],{}],[1,"auto_AU_flysaa.com_qsm",0,"^https?://(www\\.)?flysaa\\.com/",10,[3024],[{"e":3024}],[{"v":3025}],[{"c":3026}],[{"timeout":1000,"check":"none","wv":3025}],{}],[1,"auto_AU_lush.com_bdf",0,"^https?://(www\\.)?lush\\.com/",10,[],[{"e":3027}],[{"v":3027}],[{"wait":500},{"c":3027}],[{"timeout":1000,"check":"none","wv":3027}],{}],[1,"auto_AU_newyork.doverstreetmarket.com_j5q",0,"^https?://(www\\.)?newyork\\.doverstreetmarket\\.com/",10,[],[{"e":3028}],[{"v":3028}],[{"wait":500},{"c":3028}],[{"timeout":1000,"check":"none","wv":3028}],{}],[1,"auto_AU_niwaki.com_w41",0,"^https?://(www\\.)?niwaki\\.com/",10,[],[{"e":3029}],[{"v":3029}],[{"wait":500},{"c":3029}],[{"timeout":1000,"check":"none","wv":3029}],{}],[1,"auto_AU_pichunter.com_zhf",0,"^https?://(www\\.)?pichunter\\.com/",10,[],[{"e":3030}],[{"v":3030}],[{"wait":500},{"c":3030}],[{"timeout":1000,"check":"none","wv":3030}],{}],[1,"auto_AU_publicdomainreview.org_7fg",0,"^https?://(www\\.)?publicdomainreview\\.org/",10,[],[{"e":3031}],[{"v":3031}],[{"wait":500},{"c":3031}],[{"timeout":1000,"check":"none","wv":3031}],{}],[1,"auto_AU_rki.de_tp5",0,"^https?://(www\\.)?rki\\.de/",10,[],[{"e":3032}],[{"v":3032}],[{"wait":500},{"c":3032}],[{"timeout":1000,"check":"none","wv":3032}],{}],[1,"auto_AU_telekom.hu_4lu",0,"^https?://(www\\.)?telekom\\.hu/",10,[],[{"e":3033}],[{"v":3033}],[{"wait":500},{"c":3033}],[{"timeout":1000,"check":"none","wv":3033}],{}],[1,"auto_AU_tourismnewbrunswick.ca_bjd",0,"^https?://(www\\.)?tourismnewbrunswick\\.ca/",10,[],[{"e":3034}],[{"v":3034}],[{"wait":500},{"c":3034}],[{"timeout":1000,"check":"none","wv":3034}],{}],[1,"auto_AU_tripcentral.ca_v7v",0,"^https?://(www\\.)?tripcentral\\.ca/",10,[],[{"e":3035}],[{"v":3035}],[{"wait":500},{"c":3035}],[{"timeout":1000,"check":"none","wv":3035}],{}],[1,"auto_AU_u-buy.com.au_rg0",0,"^https?://(www\\.)?u-buy\\.com\\.au/",10,[],[{"e":3036}],[{"v":3036}],[{"wait":500},{"c":3036}],[{"timeout":1000,"check":"none","wv":3036}],{}],[1,"auto_CA_407etr.com_wrd",0,"^https?://(www\\.)?407etr\\.com/",10,[],[{"e":3037}],[{"v":3037}],[{"wait":500},{"c":3037}],[{"timeout":1000,"check":"none","wv":3037}],{}],[1,"auto_CA_arte.tv_7nv",0,"^https?://(www\\.)?arte\\.tv/",10,[],[{"e":3038}],[{"v":3038}],[{"c":3038}],[],{}],[1,"auto_CA_babel.hathitrust.org_i6g",0,"^https?://(www\\.)?babel\\.hathitrust\\.org/",10,[],[{"e":3039}],[{"v":3039}],[{"wait":500},{"c":3039}],[{"timeout":1000,"check":"none","wv":3039}],{}],[1,"auto_CA_bet365.bet.br_kkx",0,"^https?://(www\\.)?bet365\\.bet\\.br/",10,[],[{"e":3040}],[{"v":3040}],[{"wait":500},{"c":3040}],[{"timeout":1000,"check":"none","wv":3040}],{}],[1,"auto_CA_brazzers.com_kik",0,"^https?://(www\\.)?brazzers\\.com/",10,[],[{"e":3041}],[{"v":3041}],[{"wait":500},{"c":3041}],[{"timeout":1000,"check":"none","wv":3041}],{}],[1,"auto_CA_busbud.com_0sh",0,"^https?://(www\\.)?busbud\\.com/",10,[],[{"e":3042}],[{"v":3042}],[{"wait":500},{"c":3042}],[{"timeout":1000,"check":"none","wv":3042}],{}],[1,"auto_CA_cfo.coop_edx",0,"^https?://(www\\.)?cfo\\.coop/",10,[],[{"e":3043}],[{"v":3043}],[{"wait":500},{"c":3043}],[{"timeout":1000,"check":"none","wv":3043}],{}],[1,"auto_CA_chipolo.net_zo9",0,"^https?://(www\\.)?chipolo\\.net/",10,[],[{"e":3044}],[{"v":3044}],[{"wait":500},{"c":3044}],[{"timeout":1000,"check":"none","wv":3044}],{}],[1,"auto_CA_f6s.com_yjw",0,"^https?://(www\\.)?f6s\\.com/",10,[],[{"e":3045}],[{"v":3045}],[{"wait":500},{"c":3045}],[{"timeout":1000,"check":"none","wv":3045}],{}],[1,"auto_CA_golftown.com_zcn",0,"^https?://(www\\.)?golftown\\.com/",10,[],[{"e":3046}],[{"v":3046}],[{"wait":500},{"c":3046}],[{"timeout":1000,"check":"none","wv":3046}],{}],[1,"auto_CA_intact.ca_gax",0,"^https?://(www\\.)?intact\\.ca/",10,[],[{"e":3047}],[{"v":3047}],[{"wait":500},{"c":3047}],[{"timeout":1000,"check":"none","wv":3047}],{}],[1,"auto_CA_nationalarchives.gov.uk_vgx",0,"^https?://(www\\.)?webarchive\\.nationalarchives\\.gov\\.uk/",10,[],[{"e":3048}],[{"v":3048}],[{"wait":500},{"c":3048}],[{"timeout":1000,"check":"none","wv":3048}],{}],[1,"auto_CA_ticketsource.com_kiv",0,"^https?://(www\\.)?ticketsource\\.com/",10,[],[{"e":3049}],[{"v":3049}],[{"wait":500},{"c":3049}],[{"timeout":1000,"check":"none","wv":3049}],{}],[1,"auto_CH_android.bestsecret.com_m12_+1",0,"^https?://(www\\.)?android\\.bestsecret\\.com/|^https?://(www\\.)?orders\\.bestsecret\\.com/",10,[],[{"e":3050}],[{"v":3050}],[{"wait":500},{"c":3050}],[{"timeout":1000,"check":"none","wv":3050}],{}],[1,"auto_CH_arttv.ch_2lm",0,"^https?://(www\\.)?arttv\\.ch/",10,[],[{"e":3051}],[{"v":3051}],[{"wait":500},{"c":3051}],[{"timeout":1000,"check":"none","wv":3051}],{}],[1,"auto_CH_ascona.il-centro.ch_59k",0,"^https?://(www\\.)?ascona\\.il-centro\\.ch/",10,[],[{"e":3052}],[{"v":3052}],[{"wait":500},{"c":3052}],[{"timeout":1000,"check":"none","wv":3052}],{}],[1,"auto_CH_astag.ch_1if",0,"^https?://(www\\.)?astag\\.ch/",10,[],[{"e":3053}],[{"v":3053}],[{"wait":500},{"c":3053}],[{"timeout":1000,"check":"none","wv":3053}],{}],[1,"auto_CH_auto.swiss_z35",0,"^https?://(www\\.)?auto\\.swiss/",10,[],[{"e":3054}],[{"v":3054}],[{"wait":500},{"c":3054}],[{"timeout":1000,"check":"none","wv":3054}],{}],[1,"auto_CH_bandlab.com_jul",0,"^https?://(www\\.)?bandlab\\.com/",10,[],[{"e":3055}],[{"v":3055}],[{"wait":500},{"c":3055}],[{"timeout":1000,"check":"none","wv":3055}],{}],[1,"auto_CH_bitbox.swiss_w0n",0,"^https?://(www\\.)?bitbox\\.swiss/",10,[],[{"e":3056}],[{"v":3056}],[{"wait":500},{"c":3056}],[{"timeout":1000,"check":"none","wv":3056}],{}],[1,"auto_CH_blutspendezurich.ch_s0f",0,"^https?://(www\\.)?blutspendezurich\\.ch/",10,[],[{"e":3057}],[{"v":3057}],[{"wait":500},{"c":3057}],[{"timeout":1000,"check":"none","wv":3057}],{}],[1,"auto_CH_cardmarket.com_15t",0,"^https?://(www\\.)?cardmarket\\.com/",10,[],[{"e":3058}],[{"v":3058}],[{"wait":500},{"c":3058}],[{"timeout":1000,"check":"none","wv":3058}],{}],[1,"auto_CH_europarl.europa.eu_y2d",0,"^https?://(www\\.)?europarl\\.europa\\.eu/",10,[],[{"e":3059}],[{"v":3059}],[{"wait":500},{"c":3059}],[{"timeout":1000,"check":"none","wv":3059}],{}],[1,"auto_CH_galaxus.de_sqv_+1",0,"^https?://(www\\.)?galaxus\\.de/|^https?://(www\\.)?galaxus\\.fr/",10,[],[{"e":3060}],[{"v":3060}],[{"wait":500},{"c":3060}],[{"timeout":1000,"check":"none","wv":3060}],{}],[1,"auto_CH_instant-gaming.com_8j3",0,"^https?://(www\\.)?instant-gaming\\.com/",10,[],[{"e":3061}],[{"v":3061}],[{"wait":500},{"c":3061}],[{"timeout":1000,"check":"none","wv":3061}],{}],[1,"auto_CH_kobo.com_p4l",0,"^https?://(www\\.)?kobo\\.com/",10,[],[{"e":3062}],[{"v":3062}],[{"wait":500},{"c":3062}],[{"timeout":1000,"check":"none","wv":3062}],{}],[1,"auto_CH_louis-moto.ch_5yk",0,"^https?://(www\\.)?louis-moto\\.ch/",10,[],[{"e":3063}],[{"v":3063}],[{"wait":500},{"c":3063}],[{"timeout":1000,"check":"none","wv":3063}],{}],[1,"auto_CH_meintiptopf.ch_84l",0,"^https?://(www\\.)?meintiptopf\\.ch/",10,[],[{"e":3064}],[{"v":3064}],[{"wait":500},{"c":3064}],[{"timeout":1000,"check":"none","wv":3064}],{}],[1,"auto_CH_mrporter.com_0nl_+1",0,"^https?://(www\\.)?mrporter\\.com/|^https?://(www\\.)?net-a-porter\\.com/",10,[],[{"e":3065}],[{"v":3065}],[{"wait":500},{"c":3065}],[{"timeout":1000,"check":"none","wv":3065}],{}],[1,"auto_CH_pmphotomedia.ch_ume",0,"^https?://(www\\.)?pmphotomedia\\.ch/",10,[],[{"e":3066}],[{"v":3066}],[{"wait":500},{"c":3066}],[{"timeout":1000,"check":"none","wv":3066}],{}],[1,"auto_CH_sac-uto.ch_3gu",0,"^https?://(www\\.)?sac-uto\\.ch/",10,[],[{"e":3067}],[{"v":3067}],[{"wait":500},{"c":3067}],[{"timeout":1000,"check":"none","wv":3067}],{}],[1,"auto_CH_seetickets.com_4b2",0,"^https?://(www\\.)?seetickets\\.com/",10,[],[{"e":3068}],[{"v":3068}],[{"wait":500},{"c":3068}],[{"timeout":1000,"check":"none","wv":3068}],{}],[1,"auto_CH_transn.ch_ygb",0,"^https?://(www\\.)?transn\\.ch/",10,[],[{"e":3069}],[{"v":3069}],[{"wait":500},{"c":3069}],[{"timeout":1000,"check":"none","wv":3069}],{}],[1,"auto_CH_ubs-kidscup.ch_5oc",0,"^https?://(www\\.)?ubs-kidscup\\.ch/",10,[],[{"e":3070}],[{"v":3070}],[{"wait":500},{"c":3070}],[{"timeout":1000,"check":"none","wv":3070}],{}],[1,"auto_DE_all-inkl.com_toh",0,"^https?://(www\\.)?all-inkl\\.com/",10,[],[{"e":3071}],[{"v":3071}],[{"wait":500},{"c":3071}],[{"timeout":1000,"check":"none","wv":3071}],{}],[1,"auto_DE_bmz.de_nss",0,"^https?://(www\\.)?bmz\\.de/",10,[],[{"e":3072}],[{"v":3072}],[{"wait":500},{"c":3072}],[{"timeout":1000,"check":"none","wv":3072}],{}],[1,"auto_DE_byak.de_dcj",0,"^https?://(www\\.)?byak\\.de/",10,[],[{"e":3073}],[{"v":3073}],[{"wait":500},{"c":3073}],[{"timeout":1000,"check":"none","wv":3073}],{}],[1,"auto_DE_byte.fm_83l",0,"^https?://(www\\.)?byte\\.fm/",10,[],[{"e":3074}],[{"v":3074}],[{"wait":500},{"c":3074}],[{"timeout":1000,"check":"none","wv":3074}],{}],[1,"auto_DE_club.auto-doc.at_6xj",0,"^https?://(www\\.)?club\\.auto-doc\\.at/",10,[],[{"e":3075}],[{"v":3075}],[{"wait":500},{"c":3075}],[{"timeout":1000,"check":"none","wv":3075}],{}],[1,"auto_DE_das-ist-drin.de_e12",0,"^https?://(www\\.)?das-ist-drin\\.de/",10,[],[{"e":3076}],[{"v":3076}],[{"wait":500},{"c":3076}],[{"timeout":1000,"check":"none","wv":3076}],{}],[1,"auto_DE_eezy.nrw_9aj",0,"^https?://(www\\.)?eezy\\.nrw/",10,[],[{"e":3077}],[{"v":3077}],[{"wait":500},{"c":3077}],[{"timeout":1000,"check":"none","wv":3077}],{}],[1,"auto_DE_feierabend.de_kr4",0,"^https?://(www\\.)?feierabend\\.de/",10,[],[{"e":3078}],[{"v":3078}],[{"wait":500},{"c":3078}],[{"timeout":1000,"check":"none","wv":3078}],{}],[1,"auto_DE_feser-graf.de_qz8",0,"^https?://(www\\.)?feser-graf\\.de/",10,[],[{"e":3079}],[{"v":3079}],[{"wait":500},{"c":3079}],[{"timeout":1000,"check":"none","wv":3079}],{}],[1,"auto_DE_finanzpartner.de_13s",0,"^https?://(www\\.)?finanzpartner\\.de/",10,[],[{"e":3080}],[{"v":3080}],[{"wait":500},{"c":3080}],[{"timeout":1000,"check":"none","wv":3080}],{}],[1,"auto_DE_gasometer.de_0xw",0,"^https?://(www\\.)?gasometer\\.de/",10,[],[{"e":3081}],[{"v":3081}],[{"wait":500},{"c":3081}],[{"timeout":1000,"check":"none","wv":3081}],{}],[1,"auto_DE_immobilien.sparkasse.de_zj7",0,"^https?://(www\\.)?immobilien\\.sparkasse\\.de/",10,[2519],[{"e":3082}],[{"v":3082}],[{"c":3083}],[{"timeout":1000,"check":"none","wv":3082}],{}],[1,"auto_DE_lenovo.com_xcv",0,"^https?://(www\\.)?lenovo\\.com/",10,[],[{"e":3084}],[{"v":3084}],[{"wait":500},{"c":3084}],[{"timeout":1000,"check":"none","wv":3084}],{}],[1,"auto_DE_mitarbeiterservice.bayern.de_quh",0,"^https?://(www\\.)?mitarbeiterservice\\.bayern\\.de/",10,[],[{"e":3085}],[{"v":3085}],[{"wait":500},{"c":3085}],[{"timeout":1000,"check":"none","wv":3085}],{}],[1,"auto_DE_originalteile.mercedes-benz.de_tce",0,"^https?://(www\\.)?originalteile\\.mercedes-benz\\.de/",10,[],[{"e":3086}],[{"v":3086}],[{"wait":500},{"c":3086}],[{"timeout":1000,"check":"none","wv":3086}],{}],[1,"auto_DE_pflanzenhof-online.de_au2",0,"^https?://(www\\.)?pflanzenhof-online\\.de/",10,[],[{"e":3087}],[{"v":3087}],[{"wait":500},{"c":3087}],[{"timeout":1000,"check":"none","wv":3087}],{}],[1,"auto_DE_schwabach.de_fjr",0,"^https?://(www\\.)?schwabach\\.de/",10,[],[{"e":3088}],[{"v":3088}],[{"wait":500},{"c":3088}],[{"timeout":1000,"check":"none","wv":3088}],{}],[1,"auto_DE_schwaebisch-hall.de_0g1",0,"^https?://(www\\.)?schwaebisch-hall\\.de/",10,[],[{"e":3089}],[{"v":3089}],[{"wait":500},{"c":3089}],[{"timeout":1000,"check":"none","wv":3089}],{}],[1,"auto_DE_sellercentral.amazon.de_xi0",0,"^https?://(www\\.)?sellercentral\\.amazon\\.de/",10,[],[{"e":3090}],[{"v":3090}],[{"wait":500},{"c":3090}],[{"timeout":1000,"check":"none","wv":3090}],{}],[1,"auto_DE_sephora.de_exg",0,"^https?://(www\\.)?sephora\\.de/",10,[],[{"e":3065}],[{"v":3065}],[{"wait":500},{"c":3065}],[{"timeout":1000,"check":"none","wv":3065}],{}],[1,"auto_DE_steeltoyz.de_i51",0,"^https?://(www\\.)?steeltoyz\\.de/",10,[],[{"e":3091}],[{"v":3091}],[{"wait":500},{"c":3091}],[{"timeout":1000,"check":"none","wv":3091}],{}],[1,"auto_DE_survival-kompass.de_kv6",0,"^https?://(www\\.)?survival-kompass\\.de/",10,[],[{"e":3092}],[{"v":3092}],[{"wait":500},{"c":3092}],[{"timeout":1000,"check":"none","wv":3092}],{}],[1,"auto_DE_uni-mannheim.de_omi",0,"^https?://(www\\.)?uni-mannheim\\.de/",10,[],[{"e":3093}],[{"v":3093}],[{"wait":500},{"c":3093}],[{"timeout":1000,"check":"none","wv":3093}],{}],[1,"auto_DE_variete.de_6cc",0,"^https?://(www\\.)?variete\\.de/",10,[],[{"e":3094}],[{"v":3094}],[{"wait":500},{"c":3094}],[{"timeout":1000,"check":"none","wv":3094}],{}],[1,"auto_DE_wolt.com_jyq",0,"^https?://(www\\.)?wolt\\.com/",10,[],[{"e":3095}],[{"v":3095}],[{"wait":500},{"c":3095}],[{"timeout":1000,"check":"none","wv":3095}],{}],[1,"auto_FR_asp.gouv.fr_ytt",0,"^https?://(www\\.)?asp\\.gouv\\.fr/",10,[],[{"e":3096}],[{"v":3096}],[{"wait":500},{"c":3096}],[{"timeout":1000,"check":"none","wv":3096}],{}],[1,"auto_FR_bobvoyeur.com_qm5",0,"^https?://(www\\.)?bobvoyeur\\.com/",10,[],[{"e":3097}],[{"v":3097}],[{"wait":500},{"c":3097}],[{"timeout":1000,"check":"none","wv":3097}],{}],[1,"auto_FR_bpi.fr_l52",0,"^https?://(www\\.)?bpi\\.fr/",10,[],[{"e":3098}],[{"v":3098}],[{"wait":500},{"c":3098}],[{"timeout":1000,"check":"none","wv":3098}],{}],[1,"auto_FR_chamrousse.com_i7u",0,"^https?://(www\\.)?chamrousse\\.com/",10,[],[{"e":3099}],[{"v":3099}],[{"wait":500},{"c":3099}],[{"timeout":1000,"check":"none","wv":3099}],{}],[1,"auto_FR_cite-sciences.fr_kcx",0,"^https?://(www\\.)?cite-sciences\\.fr/",10,[],[{"e":3100}],[{"v":3100}],[{"wait":500},{"c":3100}],[{"timeout":1000,"check":"none","wv":3100}],{}],[1,"auto_FR_coutellerie-tourangelle.com_rcf",0,"^https?://(www\\.)?coutellerie-tourangelle\\.com/",10,[],[{"e":3101}],[{"v":3101}],[{"wait":500},{"c":3101}],[{"timeout":1000,"check":"none","wv":3101}],{}],[1,"auto_FR_euro-expos.com_tok",0,"^https?://(www\\.)?euro-expos\\.com/",10,[],[{"e":3102}],[{"v":3102}],[{"wait":500},{"c":3102}],[{"timeout":1000,"check":"none","wv":3102}],{}],[1,"auto_FR_glamuse.com_n32",0,"^https?://(www\\.)?glamuse\\.com/",10,[],[{"e":3103}],[{"v":3103}],[{"wait":500},{"c":3103}],[{"timeout":1000,"check":"none","wv":3103}],{}],[1,"auto_FR_gmf.fr_pxt",0,"^https?://(www\\.)?gmf\\.fr/",10,[],[{"e":3104}],[{"v":3104}],[{"wait":500},{"c":3104}],[{"timeout":1000,"check":"none","wv":3104}],{}],[1,"auto_FR_gov.br_n2f",0,"^https?://(www\\.)?gov\\.br/",10,[],[{"e":3105}],[{"v":3105}],[{"wait":500},{"c":3105}],[{"timeout":1000,"check":"none","wv":3105}],{}],[1,"auto_FR_lalibrairie.com_0lt",0,"^https?://(www\\.)?lalibrairie\\.com/",10,[],[{"e":3106}],[{"v":3106}],[{"wait":500},{"c":3106}],[{"timeout":1000,"check":"none","wv":3106}],{}],[1,"auto_FR_lesprosdelapetiteenfance.fr_bng",0,"^https?://(www\\.)?lesprosdelapetiteenfance\\.fr/",10,[],[{"e":3107}],[{"v":3107}],[{"wait":500},{"c":3107}],[{"timeout":1000,"check":"none","wv":3107}],{}],[1,"auto_FR_maboussoleaidants.fr_f8f",0,"^https?://(www\\.)?maboussoleaidants\\.fr/",10,[],[{"e":3108}],[{"v":3108}],[{"wait":500},{"c":3108}],[{"timeout":1000,"check":"none","wv":3108}],{}],[1,"auto_FR_norauto.fr_mbi",0,"^https?://(www\\.)?norauto\\.fr/",10,[],[{"e":3109}],[{"v":3109}],[{"wait":500},{"c":3109}],[{"timeout":1000,"check":"none","wv":3109}],{}],[1,"auto_FR_nouslib.com_1tl",0,"^https?://(www\\.)?nouslib\\.com/",10,[],[{"e":3110}],[{"v":3110}],[{"wait":500},{"c":3110}],[{"timeout":1000,"check":"none","wv":3110}],{}],[1,"auto_FR_oceane.breizhgo.bzh_g7u",0,"^https?://(www\\.)?oceane\\.breizhgo\\.bzh/",10,[],[{"e":3111}],[{"v":3111}],[{"wait":500},{"c":3111}],[{"timeout":1000,"check":"none","wv":3111}],{}],[1,"auto_FR_pointp.fr_2ft",0,"^https?://(www\\.)?pointp\\.fr/",10,[],[{"e":3104}],[{"v":3104}],[{"wait":500},{"c":3104}],[{"timeout":1000,"check":"none","wv":3104}],{}],[1,"auto_FR_privateaser.com_uco",0,"^https?://(www\\.)?privateaser\\.com/",10,[],[{"e":3112}],[{"v":3112}],[{"wait":500},{"c":3112}],[{"timeout":1000,"check":"none","wv":3112}],{}],[1,"auto_FR_proantic.com_oyg",0,"^https?://(www\\.)?proantic\\.com/",10,[],[{"e":3113}],[{"v":3113}],[{"wait":500},{"c":3113}],[{"timeout":1000,"check":"none","wv":3113}],{}],[1,"auto_FR_sephora.fr_k3l",0,"^https?://(www\\.)?sephora\\.fr/",10,[],[{"e":3065}],[{"v":3065}],[{"wait":500},{"c":3065}],[{"timeout":1000,"check":"none","wv":3065}],{}],[1,"auto_GB_brightondome.org_iz9",0,"^https?://(www\\.)?brightondome\\.org/",10,[],[{"e":3114}],[{"v":3114}],[{"wait":500},{"c":3114}],[{"timeout":1000,"check":"none","wv":3114}],{}],[1,"auto_GB_charlesclinkard.co.uk_0",0,"^https?://(www\\.)?charlesclinkard\\.co\\.uk/",10,[],[{"e":3115}],[{"v":3115}],[{"wait":500},{"c":3115}],[{"timeout":1000,"check":"none","wv":3115}],{}],[1,"auto_GB_chilternseeds.co.uk_0",0,"^https?://(www\\.)?chilternseeds\\.co\\.uk/",10,[],[{"e":3116}],[{"v":3116}],[{"wait":500},{"c":3116}],[{"timeout":1000,"check":"none","wv":3116}],{}],[1,"auto_GB_cpfc.co.uk_0",0,"^https?://(www\\.)?cpfc\\.co\\.uk/",10,[],[{"e":3117}],[{"v":3117}],[{"c":3117}],[],{}],[1,"auto_GB_edinburghcastle.scot_h2e",0,"^https?://(www\\.)?edinburghcastle\\.scot/",10,[],[{"e":3118}],[{"v":3118}],[{"wait":500},{"c":3118}],[{"timeout":1000,"check":"none","wv":3118}],{}],[1,"auto_GB_everysaving.co.uk_38t",0,"^https?://(www\\.)?everysaving\\.co\\.uk/",10,[],[{"e":3119}],[{"v":3119}],[{"c":3119}],[],{}],[1,"auto_GB_f6s.com_221",0,"^https?://(www\\.)?f6s\\.com/",10,[],[{"e":3120}],[{"v":3120}],[{"wait":500},{"c":3120}],[{"timeout":1000,"check":"none","wv":3120}],{}],[1,"auto_GB_fca.org.uk_9p9",0,"^https?://(www\\.)?fca\\.org\\.uk/",10,[],[{"e":3121}],[{"v":3121}],[{"wait":500},{"c":3121}],[{"timeout":1000,"check":"none","wv":3121}],{}],[1,"auto_GB_garden4less.co.uk_0",0,"^https?://(www\\.)?garden4less\\.co\\.uk/",10,[],[{"e":3122}],[{"v":3122}],[{"c":3122}],[],{}],[1,"auto_GB_golfbidder.co.uk_xs6",0,"^https?://(www\\.)?golfbidder\\.co\\.uk/",10,[],[{"e":3123}],[{"v":3123}],[{"wait":500},{"c":3123}],[{"timeout":1000,"check":"none","wv":3123}],{}],[1,"auto_GB_historicenvironment.scot_0",0,"^https?://(www\\.)?historicenvironment\\.scot/",10,[],[{"e":3124}],[{"v":3124}],[{"c":3124}],[],{}],[1,"auto_GB_kirklees.gov.uk_0",0,"^https?://(www\\.)?kirklees\\.gov\\.uk/",10,[],[{"e":3125}],[{"v":3125}],[{"c":3125}],[],{}],[1,"auto_GB_outfox.energy_6ux",0,"^https?://(www\\.)?outfox\\.energy/",10,[],[{"e":3126}],[{"v":3126}],[{"wait":500},{"c":3126}],[{"timeout":1000,"check":"none","wv":3126}],{}],[1,"auto_GB_reading.gov.uk_0",0,"^https?://(www\\.)?reading\\.gov\\.uk/",10,[],[{"e":3127}],[{"v":3127}],[{"wait":500},{"c":3127}],[{"timeout":1000,"check":"none","wv":3127}],{}],[1,"auto_GB_supremecourt.uk_0",0,"^https?://(www\\.)?supremecourt\\.uk/",10,[],[{"e":3128}],[{"v":3128}],[{"c":3128}],[{"timeout":1000,"check":"none","wv":3128}],{}],[1,"auto_GB_trove.scot_xtg",0,"^https?://(www\\.)?trove\\.scot/",10,[],[{"e":3129}],[{"v":3129}],[{"wait":500},{"c":3129}],[{"timeout":1000,"check":"none","wv":3129}],{}],[1,"auto_GB_virgin.com_0",0,"^https?://(www\\.)?virgin\\.com/",10,[],[{"e":3130}],[{"v":3130}],[{"wait":500},{"c":3130}],[{"timeout":1000,"check":"none","wv":3130}],{}],[1,"auto_GB_vrhump.com_pb5",0,"^https?://(www\\.)?vrhump\\.com/",10,[],[{"e":3131}],[{"v":3131}],[{"wait":500},{"c":3131}],[{"timeout":1000,"check":"none","wv":3131}],{}],[1,"auto_NL_beekman.nl_f9e",0,"^https?://(www\\.)?beekman\\.nl/",10,[],[{"e":3132}],[{"v":3132}],[{"wait":500},{"c":3132}],[{"timeout":1000,"check":"none","wv":3132}],{}],[1,"auto_NL_berivita.com_q3z",0,"^https?://(www\\.)?berivita\\.com/",10,[],[{"e":3133}],[{"v":3133}],[{"wait":500},{"c":3133}],[{"timeout":1000,"check":"none","wv":3133}],{}],[1,"auto_NL_bibliotheekaanzet.nl_mh6",0,"^https?://(www\\.)?bibliotheekaanzet\\.nl/",10,[],[{"e":3134}],[{"v":3134}],[{"wait":500},{"c":3134}],[{"timeout":1000,"check":"none","wv":3134}],{}],[1,"auto_NL_clinicaldiagnostics.nl_pmu",0,"^https?://(www\\.)?clinicaldiagnostics\\.nl/",10,[],[{"e":3135}],[{"v":3135}],[{"wait":500},{"c":3135}],[{"timeout":1000,"check":"none","wv":3135}],{}],[1,"auto_NL_consumentenbond.nl_53g",0,"^https?://(www\\.)?consumentenbond\\.nl/",10,[],[{"e":3136}],[{"v":3136}],[{"wait":500},{"c":3136}],[{"timeout":1000,"check":"none","wv":3136}],{}],[1,"auto_NL_discountoffice.nl_2fb",0,"^https?://(www\\.)?discountoffice\\.nl/",10,[],[{"e":3137}],[{"v":3137}],[{"wait":500},{"c":3137}],[{"timeout":1000,"check":"none","wv":3137}],{}],[1,"auto_NL_ditjesendatjes.nl_0sa",0,"^https?://(www\\.)?ditjesendatjes\\.nl/",10,[],[{"e":3138}],[{"v":3138}],[{"wait":500},{"c":3138}],[{"timeout":1000,"check":"none","wv":3138}],{}],[1,"auto_NL_duitslandinstituut.nl_d4q",0,"^https?://(www\\.)?duitslandinstituut\\.nl/",10,[],[{"e":3139}],[{"v":3139}],[{"wait":500},{"c":3139}],[{"timeout":1000,"check":"none","wv":3139}],{}],[1,"auto_NL_fietsonderdelenoutlet.nl_x8u",0,"^https?://(www\\.)?fietsonderdelenoutlet\\.nl/",10,[],[{"e":3140}],[{"v":3140}],[{"wait":500},{"c":3140}],[{"timeout":1000,"check":"none","wv":3140}],{}],[1,"auto_NL_frankenergie.nl_9xh",0,"^https?://(www\\.)?frankenergie\\.nl/",10,[],[{"e":3141}],[{"v":3141}],[{"wait":500},{"c":3141}],[{"timeout":1000,"check":"none","wv":3141}],{}],[1,"auto_NL_gezondheidenwetenschap.be_zgi",0,"^https?://(www\\.)?gezondheidenwetenschap\\.be/",10,[],[{"e":3142}],[{"v":3142}],[{"wait":500},{"c":3142}],[{"timeout":1000,"check":"none","wv":3142}],{}],[1,"auto_NL_independer.nl_ind",0,"^https?://(www\\.)?independer\\.nl/",10,[3143],[{"e":3144}],[{"v":3144}],[{"c":3144}],[{"check":"none","timeout":2000,"wv":3143}],{}],[1,"auto_NL_isvw.nl_7x0",0,"^https?://(www\\.)?isvw\\.nl/",10,[],[{"e":3145}],[{"v":3145}],[{"wait":500},{"c":3145}],[{"timeout":1000,"check":"none","wv":3145}],{}],[1,"auto_NL_kaartje2go.nl_ecw",0,"^https?://(www\\.)?kaartje2go\\.nl/",10,[],[{"e":3146}],[{"v":3146}],[{"wait":500},{"c":3146}],[{"timeout":1000,"check":"none","wv":3146}],{}],[1,"auto_NL_lakenhal.nl_3go",0,"^https?://(www\\.)?lakenhal\\.nl/",10,[],[{"e":3147}],[{"v":3147}],[{"wait":500},{"c":3147}],[{"timeout":1000,"check":"none","wv":3147}],{}],[1,"auto_NL_makro.nl_ror",0,"^https?://(www\\.)?makro\\.nl/",10,[],[{"e":3148}],[{"v":3148}],[{"wait":500},{"c":3148}],[{"timeout":1000,"check":"none","wv":3148}],{}],[1,"auto_NL_matrassencheck.nl_cap",0,"^https?://(www\\.)?matrassencheck\\.nl/",10,[],[{"e":3149}],[{"v":3149}],[{"wait":500},{"c":3149}],[{"timeout":1000,"check":"none","wv":3149}],{}],[1,"auto_NL_mijn.simyo.nl_xm9",0,"^https?://(www\\.)?mijn\\.simyo\\.nl/",10,[],[{"e":3150}],[{"v":3150}],[{"wait":500},{"c":3150}],[{"timeout":1000,"check":"none","wv":3150}],{}],[1,"auto_NL_mijngelderland.nl_rkj",0,"^https?://(www\\.)?mijngelderland\\.nl/",10,[],[{"e":3151}],[{"v":3151}],[{"wait":500},{"c":3151}],[{"timeout":1000,"check":"none","wv":3151}],{}],[1,"auto_NL_nec-nijmegen.nl_04y",0,"^https?://(www\\.)?nec-nijmegen\\.nl/",10,[],[{"e":3152}],[{"v":3152}],[{"wait":500},{"c":3152}],[{"timeout":1000,"check":"none","wv":3152}],{}],[1,"auto_NL_planteenolijfboom.nl_pdo",0,"^https?://(www\\.)?planteenolijfboom\\.nl/",10,[],[{"e":3153}],[{"v":3153}],[{"wait":500},{"c":3153}],[{"timeout":1000,"check":"none","wv":3153}],{}],[1,"auto_NL_psv.nl_2pt",0,"^https?://(www\\.)?psv\\.nl/",10,[],[{"e":3154}],[{"v":3154}],[{"wait":500},{"c":3154}],[{"timeout":1000,"check":"none","wv":3154}],{}],[1,"auto_NL_schaapcitroen.nl_6v0",0,"^https?://(www\\.)?schaapcitroen\\.nl/",10,[],[{"e":3155}],[{"v":3155}],[{"wait":500},{"c":3155}],[{"timeout":1000,"check":"none","wv":3155}],{}],[1,"auto_NL_scouting.nl_ue4",0,"^https?://(www\\.)?scouting\\.nl/",10,[],[{"e":3156}],[{"v":3156}],[{"wait":500},{"c":3156}],[{"timeout":1000,"check":"none","wv":3156}],{}],[1,"auto_NL_slachtofferhulp.nl_4m4",0,"^https?://(www\\.)?slachtofferhulp\\.nl/",10,[],[{"e":3157}],[{"v":3157}],[{"wait":500},{"c":3157}],[{"timeout":1000,"check":"none","wv":3157}],{}],[1,"auto_NL_stadsschouwburg-utrecht.nl_tcz",0,"^https?://(www\\.)?stadsschouwburg-utrecht\\.nl/",10,[],[{"e":3158}],[{"v":3158}],[{"wait":500},{"c":3158}],[{"timeout":1000,"check":"none","wv":3158}],{}],[1,"auto_NL_stedelijkmuseumschiedam.nl_y6j",0,"^https?://(www\\.)?stedelijkmuseumschiedam\\.nl/",10,[],[{"e":3159}],[{"v":3159}],[{"wait":500},{"c":3159}],[{"timeout":1000,"check":"none","wv":3159}],{}],[1,"auto_NL_ticketswap.com_d3j",0,"^https?://(www\\.)?ticketswap\\.com/",10,[],[{"e":3160}],[{"v":3160}],[{"wait":500},{"c":3160}],[{"timeout":1000,"check":"none","wv":3160}],{}],[1,"auto_NL_uit.inapeldoorn.nl_gt5",0,"^https?://(www\\.)?uit\\.inapeldoorn\\.nl/",10,[],[{"e":3161}],[{"v":3161}],[{"wait":500},{"c":3161}],[{"timeout":1000,"check":"none","wv":3161}],{}],[1,"auto_NL_vlaanderen.be_c8w",0,"^https?://(www\\.)?vlaanderen\\.be/",10,[],[{"e":3162}],[{"v":3162}],[{"wait":500},{"c":3162}],[{"timeout":1000,"check":"none","wv":3162}],{}],[1,"auto_NL_werkenbijdefensie.nl_0cv",0,"^https?://(www\\.)?werkenbijdefensie\\.nl/",10,[],[{"e":3163}],[{"v":3163}],[{"wait":500},{"c":3163}],[{"timeout":1000,"check":"none","wv":3163}],{}],[1,"auto_NL_zuidas.nl_abm",0,"^https?://(www\\.)?zuidas\\.nl/",10,[],[{"e":3164}],[{"v":3164}],[{"wait":500},{"c":3164}],[{"timeout":1000,"check":"none","wv":3164}],{}],[1,"auto_NO_apxml.com_l6n",0,"^https?://(www\\.)?apxml\\.com/",10,[],[{"e":3165}],[{"v":3165}],[{"wait":500},{"c":3165}],[{"timeout":1000,"check":"none","wv":3165}],{}],[1,"auto_NO_arbetsformedlingen.se_wxz",0,"^https?://(www\\.)?arbetsformedlingen\\.se/",10,[],[{"e":3166}],[{"v":3166}],[{"wait":500},{"c":3166}],[{"timeout":1000,"check":"none","wv":3166}],{}],[1,"auto_NO_avanza.se_b5b",0,"^https?://(www\\.)?avanza\\.se/",10,[],[{"e":3167}],[{"v":3167}],[{"wait":500},{"c":3167}],[{"timeout":1000,"check":"none","wv":3167}],{}],[1,"auto_NO_hotelfinse1222.no_zpm",0,"^https?://(www\\.)?hotelfinse1222\\.no/",10,[],[{"e":3153}],[{"v":3153}],[{"wait":500},{"c":3153}],[{"timeout":1000,"check":"none","wv":3153}],{}],[1,"auto_NO_jaksta.com_own",0,"^https?://(www\\.)?jaksta\\.com/",10,[],[{"e":3168}],[{"v":3168}],[{"wait":500},{"c":3168}],[{"timeout":1000,"check":"none","wv":3168}],{}],[1,"auto_NO_ledigajobb.se_tx3",0,"^https?://(www\\.)?ledigajobb\\.se/",10,[],[{"e":3169}],[{"v":3169}],[{"wait":500},{"c":3169}],[{"timeout":1000,"check":"none","wv":3169}],{}],[1,"auto_NO_swedbank.se_63w",0,"^https?://(www\\.)?swedbank\\.se/",10,[],[{"e":3170}],[{"v":3170}],[{"wait":500},{"c":3170}],[{"timeout":1000,"check":"none","wv":3170}],{}],[1,"auto_NO_tingstad.com_z23",0,"^https?://(www\\.)?tingstad\\.com/",10,[],[{"e":3171}],[{"v":3171}],[{"wait":500},{"c":3171}],[{"timeout":1000,"check":"none","wv":3171}],{}],[1,"auto_NO_webank.it_6rx",0,"^https?://(www\\.)?webank\\.it/",10,[],[{"e":3172}],[{"v":3172}],[{"wait":500},{"c":3172}],[{"timeout":1000,"check":"none","wv":3172}],{}],[1,"auto_US_amazon.jobs_0",0,"^https?://(www\\.)?amazon\\.jobs/",10,[],[{"e":3173}],[{"v":3173}],[{"wait":500},{"c":3173}],[{"timeout":1000,"check":"none","wv":3173}],{}],[1,"auto_US_emagine-entertainment.com_0",0,"^https?://(www\\.)?emagine-entertainment\\.com/",10,[],[{"e":3174}],[{"v":3174}],[{"wait":500},{"c":3174}],[{"timeout":1000,"check":"none","wv":3174}],{}],[1,"auto_US_forum.prusa3d.com_0",0,"^https?://(www\\.)?forum\\.prusa3d\\.com/",10,[],[{"e":3175}],[{"v":3175}],[{"text":"Reject All","c":3175}],[],{}],[1,"auto_US_musicnotes.com_0",0,"^https?://(www\\.)?musicnotes\\.com/",10,[],[{"exists":["#polaris-css-lockdown-container",".polaris-consent-widget"]}],[{"visible":["#polaris-css-lockdown-container",".polaris-consent-widget"]}],[{"if":{"exists":["#polaris-css-lockdown-container","[data-testid='oneClickOptOutLink']"]},"then":[{"waitForThenClick":["#polaris-css-lockdown-container","[data-testid='oneClickOptOutLink']"]}],"else":[{"hide":["#polaris-css-lockdown-container",".polaris-consent-widget"]}]}],[],{}],[1,"auto_US_semrush.com_0",0,"^https?://(www\\.)?semrush\\.com/",10,[],[{"e":3176}],[{"v":3176}],[{"wait":500},{"c":3176}],[{"timeout":1000,"check":"none","wv":3176}],{}],[1,"autohero",2,"^https?://(www\\.)?autohero\\.com/",22,[],[{"e":3177}],[{"v":3177}],[{"c":3177},{"wv":3178},{"if":{"e":3179},"then":[{"all":true,"k":3179}]},{"c":3177}],[{"cc":3180}],{}],[1,"autokostencheck.de",0,"^https?://(www\\.)?autokostencheck\\.de/",10,[3181,3182],[{"e":3183}],[{"any":[{"check":"any","v":3184},{"visible":["#cmpwrapper","#cmpbox .cmpmore"],"check":"any"}]}],[{"waitForVisible":["#cmpwrapper","#cmpbox .cmpmore"],"timeout":2000,"check":"any","optional":true},{"if":{"visible":["#cmpwrapper","#cmpbox .cmpmore"],"check":"any"},"then":[{"eval":"EVAL_CONSENTMANAGER_3"}]},{"timeout":2000,"check":"any","optional":true,"wv":3184},{"if":{"check":"any","v":3184},"then":[{"k":3184},{"c":3185}]}],[{"eval":"EVAL_CONSENTMANAGER_5"},{"eval":"EVAL_COOKIEFIRST_0"}],{}],[1,"autotrader-za",2,"^https?://(\\w+\\.)?autotrader\\.co\\.za/",22,[1926],[{"e":3186}],[{"v":3186}],[{"c":3187},{"wv":3188},{"if":{"e":3189},"then":[{"all":true,"k":3189}]},{"retry":2,"retryInterval":1500,"c":3188}],[{"cc":3190}],{}],[1,"aviasales",2,"^https?://(www\\.)?aviasales\\.[a-z]+/",22,[3191],[{"e":3192}],[{"v":3193}],[{"c":3192},{"timeout":3000,"w":3194},{"all":true,"optional":true,"k":3195},{"c":3196}],[{"cc":656}],{}],[1,"aviasales-cosmetic",1,"^https?://(www\\.)?aviasales\\.[a-z]+/",22,[3191],[{"e":3193},{"negated":true,"e":3192}],[{"v":3193}],[{"h":3191}],[{"check":"none","v":3193}],{}],[1,"axesor",2,"^https?://([\\w-]+\\.)?axesor\\.es/",22,[3197],[{"e":3198}],[{"v":3198}],[{"c":3198}],[{"cc":3199}],{}],[1,"aytm",2,"^https?://(www\\.|)?aytm\\.com/",22,[612],[{"e":3200}],[{"v":3200}],[{"c":3200}],[],{}],[1,"b1ng-cc",2,"^https?://(www\\.)?(giorni-festivi\\.it|feiertag\\.co|dia-festivo\\.es)/",22,[3201],[{"e":3202}],[{"v":3202}],[{"c":3202},{"timeout":5000,"optional":true,"w":3203},{"if":{"e":3203},"then":[{"optional":true,"k":1250},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[{"cc":3204}],{}],[1,"babylist",2,"^https?://(www\\.)?babylist\\.com/",22,[3205,3206],[{"e":3205}],[{"v":3207}],[{"c":3207},{"timeout":2000,"optional":true,"c":3208}],[],{}],[1,"babylonbee",2,"^https?://(www\\.)?babylonbee\\.com/",22,[],[{"e":3209}],[{"v":3209}],[{"retry":3,"c":3209}],[{"check":"none","v":3209}],{}],[1,"bahn-de",0,"^https://([\\w-]+\\.)?bahn\\.de/",10,[],[{"exists":["body > div:first-child","#consent-layer"]}],[{"visible":["body > div:first-child","#consent-layer"]}],[{"waitForThenClick":["body > div:first-child","#consent-layer .js-accept-essential-cookies"]}],[{"eval":"EVAL_BAHN_TEST"}],{"intermediate":false}],[1,"bakeca",2,"^https?://([\\w-]+\\.)?bakecaincontrii\\.com/",22,[],[{"e":3210}],[{"v":3211}],[{"c":3212}],[{"check":"none","timeout":2000,"wv":3211}],{}],[1,"banamex",2,"^https?://(www\\.)?banamex\\.com/",22,[3213],[{"e":3214}],[{"e":3214},{"negated":true,"cc":3215}],[{"waitForThenClick":["cmp-cookie-bar","button.cmp-cookie-bar-close"]}],[{"cc":3216}],{}],[1,"bandcamp.com",2,"^https://([a-z0-9-]+\\.)?bandcamp\\.com",22,[],[{"e":3217}],[{"any":[{"v":3218},{"visible":["menu-bar",".cookie-dialog-initial"]},{"visible":["page-footer",".cookie-dialog-initial"]}]}],[{"any":[{"timeout":500,"c":3219},{"waitForThenClick":["menu-bar",".cookie-dialog-initial button.g-button.outline"],"timeout":500},{"waitForThenClick":["page-footer",".cookie-dialog-initial button.g-button.outline"],"timeout":500}]}],[{"wait":500},{"cc":3220}],{}],[1,"bankmillennium.pl",2,"^https?://(www\\.)?bankmillennium\\.pl/",22,[3221],[{"e":3221}],[{"v":3221}],[{"waitForThenClick":["#cookie_modal_placeholder dialog.bm-modal--cookie","xpath///button[contains(normalize-space(.), 'Odrzu')]"]}],[{"cc":3222},{"cc":3223}],{}],[1,"banknorwegian",2,"^https?://(www\\.)?banknorwegian\\.(no|se|dk|fi|de|es)/",22,[3224],[{"e":3225}],[{"v":3226}],[{"c":3226},{"wv":3227},{"all":true,"optional":true,"k":3228},{"k":3227},{"check":"none","timeout":3000,"optional":true,"wv":3227}],[{"check":"none","v":3229}],{}],[1,"batteriexperten.com",2,"^https?://(\\w+\\.)?(batteriexperten\\.com|teknikdelar\\.se|teknikkdeler\\.no|teknikdele\\.dk|tekniikkaosat\\.fi)/",22,[3230],[{"e":3231}],[{"v":3231}],[{"if":{"e":3232},"then":[{"c":3233}],"else":[{"c":3234},{"wv":3235},{"all":true,"optional":true,"k":3236},{"c":3237}]},{"check":"none","wv":3231}],[{"cc":3238}],{}],[1,"bayern-matomo",2,"^https?://([\\w-]+\\.)*bayern\\.de/",22,[],[{"e":3239}],[{"v":3239}],[{"c":3239}],[{"timeout":2000,"check":"none","wv":3240}],{}],[1,"bbc.com",2,"^https://(www\\.)?bbc\\.(com|co\\.uk)/",22,[3241,3242],[{"any":[{"e":3243},{"e":3244}]}],[{"any":[{"v":3243},{"v":3244}]}],[{"if":{"e":3244},"then":[{"c":3244}],"else":[{"c":3245}]}],[{"wait":500},{"cc":3246}],{}],[1,"bbc.com-orb-cosmetic",1,"^https://(www\\.)?bbc\\.(com|co\\.uk)/",22,[3247],[{"e":3248}],[{"v":3248}],[{"h":3247}],[{"check":"none","v":3249}],{}],[1,"bcferries.com",2,"^https?://(\\w+\\.)?bcferries\\.com/",22,[3250],[{"e":3251}],[{"v":3250}],[{"c":3252},{"c":3253},{"c":3254}],[],{}],[1,"berelax.com",2,"^https://(www\\.)?berelax\\.com/",22,[3255],[{"e":3256}],[{"v":3257}],[{"c":3258},{"check":"none","timeout":2000,"wv":3257}],[],{}],[1,"bestsecret",2,"^https?://(www\\.)?bestsecret\\.com/",10,[],[{"e":3259}],[{"v":3259}],[{"c":3259}],[{"timeout":2000,"check":"none","wv":3259}],{}],[1,"bet365",2,"^https?://(www\\.)?bet365\\.[a-z.]+/",22,[3260],[{"e":3261}],[{"v":3261}],[{"c":3261}],[{"timeout":1000,"check":"none","wv":3262}],{}],[1,"betlive",2,"^https?://(\\w+\\.)?betlive\\.com/",22,[3263],[{"e":3263}],[{"v":3263}],[{"c":3264}],[{"check":"none","timeout":1000,"wv":3263}],{}],[1,"betway-africa",2,"^https?://(www\\.)?betway\\.(co\\.|com\\.)?[a-z]{2}/",22,[3265],[{"e":3266}],[{"v":3266}],[{"c":3266}],[{"cc":3267}],{}],[1,"bgk.pl",2,"^https?://(www\\.)?bgk\\.pl/",22,[3268],[{"e":3269}],[{"v":3270}],[{"retry":3,"c":3271},{"wv":3269},{"all":true,"optional":true,"k":3272},{"c":3273}],[{"cc":3274}],{}],[1,"biblia-online.pl",1,"^https?://(\\w+\\.)?biblia-online\\.pl/",10,[3275],[{"e":3276}],[{"v":3275}],[{"h":3275}],[{"check":"none","v":3275}],{}],[1,"bibliotheek-nl",0,"^https?://(?:www\\.)?(?:onlinebibliotheek|bibliotheek)\\.nl/",10,[3277],[{"e":3278}],[{"v":3277}],[{"c":3279}],[],{}],[1,"bing.com-notice",2,"^https?://(\\w+\\.)?bing\\.com/",22,[3280],[{"e":3281}],[{"v":3280}],[{"wv":3282},{"eval":"EVAL_BING_NOTICE_CLOSE"}],[{"check":"none","v":3280}],{}],[2,"bing.com-notice-cosmetic",1,"^https?://(\\w+\\.)?bing\\.com/",22,[3283],[{"e":3283}],[{"v":3283}],[{"h":3283},{"addStyle":"top: 0 !important","selector":"header#hdr","optional":true}],[{"check":"none","v":3283}],{}],[1,"bitauto",2,"^https?://(\\w+\\.)?bitauto\\.com/",22,[3284],[{"e":3285}],[{"v":3285}],[{"c":3285},{"timeout":4000,"optional":true,"wv":2387},{"if":{"v":2387},"then":[{"k":1250},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[{"cc":3286}],{}],[1,"blastingnews",2,"^https?://(\\w+\\.)?blastingnews\\.com/",22,[3287],[{"e":3288}],[{"v":3288}],[{"c":3289}],[{"wait":500},{"cc":3290}],{}],[1,"blitzrechner",2,"^https?://(www\\.)?blitzrechner\\.de/",22,[3291],[{"e":3291}],[{"v":3292}],[{"all":true,"optional":true,"k":3293},{"c":3294}],[{"cc":3295}],{}],[1,"bn-org-pl",2,"^https?://([a-z0-9-]+\\.)?bn\\.org\\.pl/",22,[1925],[{"e":3296}],[{"v":3297}],[{"c":3296},{"check":"none","timeout":2000,"wv":3297}],[{"cc":3298}],{}],[1,"bo3.gg",2,"^https?://([a-z0-9-]+\\.)?bo3\\.gg/",22,[3299],[{"e":3299}],[{"v":3300}],[{"c":3301},{"wv":3302},{"all":true,"optional":true,"k":3303},{"c":3304}],[{"cc":3305}],{}],[1,"bokadirekt.se",2,"^https?://(\\w+\\.)?bokadirekt\\.se/",22,[],[{"e":3306}],[{"v":3306}],[{"c":3307},{"wv":3308},{"if":{"e":3309},"then":[{"all":true,"k":3309}]},{"k":3308}],[{"cc":3310}],{}],[1,"bokio",2,"^https?://(www\\.)?bokio\\.(se|co\\.uk)/",22,[1079],[{"e":3311}],[{"v":3312}],[{"c":3311}],[{"cc":3313}],{}],[1,"brainshare",2,"^https?://([\\w-]+\\.)?brainshare\\.pl/",22,[3314],[{"e":3315}],[{"v":3314}],[{"c":3315}],[{"cc":3316}],{}],[1,"brandsforstudents.ch",2,"^https?://(www\\.)?brandsfor(students|employees)\\.ch/",22,[3317],[{"e":3318}],[{"v":3317}],[{"c":3318},{"w":3319},{"all":true,"optional":true,"k":3320},{"c":3321}],[{"cc":3322}],{}],[1,"breuninger",2,"^https://(www\\.)?breuninger\\.com/",22,[3323],[{"e":3324}],[{"v":3325}],[{"c":3324}],[{"cc":3326}],{}],[1,"bricklink",2,"^https?://([a-z0-9-]+\\.)?bricklink\\.com/",22,[3327],[{"e":3327}],[{"v":3327}],[{"c":3328}],[{"cc":3329}],{}],[1,"bringatrailer",2,"^https?://(www\\.)?bringatrailer\\.com/",22,[],[{"e":3330},{"cc":3331}],[{"v":3332}],[{"c":3330}],[{"cc":3333}],{}],[1,"bt-com-au",2,"^https?://(www\\.)?bt\\.com\\.au/",22,[3334],[{"e":3334}],[{"v":3335}],[{"c":3336}],[{"check":"none","timeout":1000,"wv":3334}],{}],[1,"buonmedico",2,"^https?://(www\\.)?buonmedico\\.it/",22,[3337],[{"e":3338}],[{"v":3338}],[{"c":3338}],[{"cc":3339}],{}],[1,"calclife.net",2,"^https?://(www\\.)?calclife\\.net/",22,[3340],[{"e":3341}],[{"v":3341}],[{"c":3341},{"wv":3342},{"if":{"e":3343},"then":[{"k":3344}]},{"k":3345}],[],{}],[1,"calcolo.tools",2,"^https?://(www\\.)?calcolo\\.tools/",22,[3346],[{"v":3347}],[{"v":3347}],[{"c":3347},{"timeout":5000,"optional":true,"w":3203},{"if":{"e":3203},"then":[{"optional":true,"k":1250},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[{"check":"none","v":3346}],{}],[1,"canva",2,"^https?://(www\\.)?canva\\.com/",22,[3348],[{"e":3348}],[{"v":3348}],[{"c":3349},{"c":3350},{"c":3351}],[{"wait":1000},{"cc":3352}],{}],[1,"canyon.com",2,"^https://www\\.canyon\\.com/",22,[3353],[{"e":3353}],[{"v":3353}],[{"k":3354},{"c":3355}],[],{}],[1,"capitalone-ca",2,"^https://(www\\.)?capitalone\\.ca/",22,[],[{"e":3356}],[{"v":3356}],[{"c":3356}],[{"cc":3357}],{}],[1,"carpetaciudadana",2,"^https?://(\\w+\\.)?carpetaciudadana\\.gob\\.es/",22,[3358],[{"e":3359}],[{"v":3360}],[{"c":3359},{"wv":3361},{"if":{"e":3362},"then":[{"k":3361}]},{"retry":2,"retryInterval":600,"c":3363}],[{"cc":3364}],{}],[1,"carre.nl",2,"^https?://(www\\.)?carre\\.nl/",10,[3365],[{"e":3366}],[{"v":3365}],[{"c":3366}],[],{}],[1,"casier-judiciaire-justice-gouv-fr",2,"^https?://casier-judiciaire\\.justice\\.gouv\\.fr/",22,[3367],[{"e":3368}],[{"v":3367}],[{"c":3369},{"check":"none","timeout":2000,"optional":true,"wv":3367}],[{"check":"none","v":3367}],{}],[1,"ccm-net",1,"^https?://([\\w-]+\\.)?ccm\\.net/",22,[116,3370],[{"any":[{"e":117},{"e":3370}]}],[{"any":[{"v":116},{"v":3370}]}],[{"h":3370},{"if":{"v":116},"then":[{"waitForThenClick":["iframe[srcdoc*='frame-root']",".button__skip"]}]}],[],{}],[1,"cdu-edu-au",1,"^https?://(\\w+\\.)?cdu\\.edu\\.au/",22,[3371],[{"e":3372}],[{"v":3371}],[{"h":3371}],[],{}],[1,"chairish",2,"^https?://(www\\.)?chairish\\.com/",22,[3373],[{"e":3374}],[{"v":3375}],[{"c":3374},{"wv":3376},{"all":true,"optional":true,"k":3377},{"c":3378}],[{"cc":3379}],{}],[1,"championat",2,"^https?://(\\w+\\.)?championat\\.com/",22,[3380],[{"e":3381}],[{"v":3382}],[{"c":3381}],[{"check":"none","v":3382}],{}],[1,"channel4.com",2,"^https?://(www\\.)?channel4\\.com/",10,[340,3383],[{"e":3384}],[{"v":3384}],[{"c":3385}],[{"cc":3386}],{}],[1,"charliehebdo",2,"^https?://(www\\.)?charliehebdo\\.fr/",10,[],[{"e":3387}],[{"v":3388}],[{"c":3387},{"any":[{"timeout":2000,"wv":3389},{"k":3387}]},{"wv":3389},{"k":3389}],[{"timeout":2000,"check":"none","wv":3390}],{}],[1,"chatgpt",0,"^https?://(\\w+\\.)?chatgpt\\.com/",10,[3391],[{"e":3392}],[{"v":3393}],[{"c":3392}],[{"timeout":1000,"check":"none","wv":3394}],{}],[1,"chemicalbook",1,"^https?://(\\w+\\.)?chemicalbook\\.com/",22,[3395],[{"e":3396}],[{"v":3395}],[{"h":3395}],[],{}],[1,"chimnie-co-uk",2,"^https?://(\\w+\\.)?chimnie\\.co\\.uk/",22,[3397],[{"e":3397}],[{"v":3397}],[{"c":3398},{"c":3399}],[{"check":"none","timeout":2000,"wv":3397}],{}],[1,"chomikuj",2,"^https?://(\\w+\\.)?chomikuj\\.pl/",22,[],[{"e":3400}],[{"v":3400}],[{"c":3400}],[{"check":"none","timeout":2000,"wv":3401}],{}],[1,"citizensadvice",2,"^https?://(\\w+\\.)?citizensadvice\\.org\\.uk/",22,[3402],[{"e":3403}],[{"v":3403}],[{"c":3403},{"timeout":2000,"optional":true,"c":3404}],[{"cc":941}],{}],[1,"civilservicejobs-service-gov-uk",2,"^https?://(\\w+\\.)?civilservicejobs\\.service\\.gov\\.uk/",22,[3405],[{"e":3406}],[{"v":3406}],[{"c":3406},{"check":"none","timeout":2000,"optional":true,"wv":3405}],[{"cc":3407}],{}],[1,"clasohlson.com",2,"^https?://(www\\.)?clasohlson\\.com/",22,[3408],[{"e":3409}],[{"v":3410}],[{"retry":10,"retryInterval":500,"c":3411},{"check":"none","wv":3410}],[{"cc":3412}],{}],[1,"clicks.co.za",2,"^https?://(\\w+\\.)?clicks\\.co\\.za/",22,[3413],[{"e":3414}],[{"v":3414}],[{"c":3414},{"wv":3415},{"if":{"e":3416},"then":[{"k":3417}]},{"c":3415}],[{"cc":3418}],{}],[1,"cnmc.gob.es",2,"^https?://(\\w+\\.)?cnmc\\.gob\\.es/",22,[3419],[{"e":3419}],[{"v":3420},{"e":3421}],[{"c":3422},{"timeout":2000,"check":"none","wv":3420}],[],{}],[1,"commonlit",2,"^https?://(\\w+\\.)?commonlit\\.org/",22,[3423],[{"e":3424}],[{"v":3425}],[{"c":3424},{"wv":3426},{"all":true,"optional":true,"k":3427},{"c":3428}],[{"cc":3429},{"cc":3430}],{}],[3,"community.screwfix.com",2,"^https?://community\\.screwfix\\.com/",10,[3431],[{"e":3432}],[{"v":3432}],[{"c":3433},{"stylesheet":"#consent-banner::before { display: none !important; }","stylesheetId":"screwfix-backdrop"}],[{"cc":3434}],{}],[1,"comparandonos",2,"^https?://(www\\.)?comparandonos\\.com/",10,[50],[{"e":3435}],[{"v":50}],[{"c":3435},{"wv":3436},{"if":{"e":3437},"then":[{"k":3438}]},{"if":{"e":3439},"then":[{"k":3440}]},{"k":3436}],[{"timeout":1000,"check":"none","wv":3441},{"check":"none","v":50}],{}],[1,"concordia-ch",2,"^https://(\\w+\\.)?concordia\\.(ch|li)/",22,[3442],[{"e":3442}],[{"v":3443}],[{"c":3444}],[{"cc":3445}],{}],[1,"conjointly",2,"^https://(www\\.)?conjointly\\.com/",22,[3446],[{"e":3447}],[{"v":3447}],[{"if":{"e":3448},"then":[{"k":3449}]},{"c":3450}],[{"cc":3451}],{}],[1,"consilium-europa-eu",2,"^https://(www\\.)?consilium\\.europa\\.eu/",22,[],[{"e":3452}],[{"visible":["gsc-cookie-banner","dialog[data-consent-banner]"]}],[{"waitForThenClick":["gsc-cookie-banner",".gsc-cookie-banner__actions gsc-button:first-child"]}],[{"waitForVisible":["gsc-cookie-banner","dialog[data-consent-banner]"],"check":"none","timeout":2000}],{}],[1,"controlgame",2,"^https?://(www\\.)?controlgame\\.com/",22,[],[{"e":3453}],[{"v":3453}],[{"retry":10,"retryInterval":500,"c":3453}],[{"cc":929}],{}],[1,"copaamerica",1,"^https://(www\\.)?copaamerica\\.com/",22,[3454],[{"e":3454}],[{"v":3454}],[{"h":3454}],[],{}],[1,"costco",1,"^https?://([\\w-]+\\.)*costco(businesscentre|businessdelivery)?\\.(ca|com)/",22,[3455],[{"e":3456}],[{"v":3455}],[{"h":3457}],[],{}],[1,"creditunionsa",1,"^https?://(www\\.)?creditunionsa\\.com\\.au/",22,[3458],[{"e":3459}],[{"v":3458}],[{"h":3458}],[],{}],[1,"crtm",2,"^https?://(\\w+\\.)?crtm\\.es/",22,[50,3460],[{"e":3461}],[{"v":50}],[{"c":3461},{"c":3462}],[{"cc":3463}],{}],[1,"cstudios",1,"^https?://(\\w+\\.)?cstudios\\.pl/",22,[3464],[{"e":3465}],[{"v":3465}],[{"h":3464}],[{"check":"none","v":3464}],{}],[1,"csu-landtag-de",2,"^https://(www\\.|)?csu-landtag\\.de",22,[3466],[{"e":3466}],[{"v":3466}],[{"k":3467}],[],{}],[1,"ctv-disneyonice",2,"^https://www\\.ctv\\.co\\.jp/disneyonice(?:/|[?#]|$)",22,[3468],[{"e":3469}],[{"v":3469}],[{"c":3470}],[{"cc":3471}],{}],[1,"cuvva.com",0,"^https://(www\\.)?cuvva\\.com/",22,[],[{"e":3472}],[{"v":3472},{"negated":true,"cc":3473}],[{"retry":10,"retryInterval":500,"c":3474},{"wait":500},{"if":{"v":3474},"then":[{"retry":10,"retryInterval":500,"c":3474}]}],[{"cc":3475}],{}],[1,"dalecarnegie",2,"^https?://(\\w+\\.)?dalecarnegie\\.com/",22,[],[{"e":3476}],[{"v":3477}],[{"c":3476},{"wv":3478},{"all":true,"optional":true,"k":3479},{"k":3478}],[{"cc":3480}],{}],[1,"darkounity.com",2,"^https://(www\\.)?darkounity\\.com/",22,[3481],[{"exists":["gdpr-consent-popup","[data-action='necessary-only']"]}],[{"visible":["gdpr-consent-popup",".banner"]}],[{"waitForThenClick":["gdpr-consent-popup","[data-action='necessary-only']"]}],[{"waitForVisible":["gdpr-consent-popup",".banner"],"timeout":2000,"check":"none"}],{}],[1,"datezone",2,"^https?://(\\w+\\.)?datezone\\.com/",22,[3482],[{"e":3483}],[{"v":3482}],[{"c":3484},{"w":3485},{"all":true,"optional":true,"k":3486},{"c":3487},{"check":"none","timeout":3000,"wv":3482}],[{"cc":3488}],{}],[1,"dedeman.ro",2,"^https?://(www\\.)?dedeman\\.ro/",22,[409],[{"e":3489}],[{"v":409}],[{"c":3489}],[{"cc":3490}],{}],[1,"deliveroo",2,"^https?://(\\w+\\.)?deliveroo\\.(co\\.uk|\\w+)/",22,[3491],[{"e":3491}],[{"v":3491}],[{"c":3492},{"check":"none","wv":3491}],[{"cc":2538}],{}],[2,"depop",1,"^https://(www\\.)?depop\\.com/",22,[2495,3493],[{"e":2495}],[{"visible":["#transcend-consent-manager","#consentManagerMainDialog"]}],[{"h":2495},{"h":3493},{"timeout":3000,"optional":true,"w":3493},{"addStyle":"overflow: auto !important","selector":"body","optional":true}],[],{}],[1,"dhbbank",2,"^https?://(www\\.)?dhbbank\\.(com|nl|be|de)/",22,[3494],[{"e":3495}],[{"v":3495}],[{"c":3495}],[{"check":"none","timeout":3000,"wv":3494},{"cc":3496}],{}],[1,"diag.pl",2,"^https?://(\\w+\\.)?diag\\.pl/",22,[],[{"e":3497}],[{"v":3497}],[{"c":3497}],[{"check":"none","timeout":3000,"wv":3497}],{}],[1,"dijklander",2,"^https?://(www\\.)?dijklander\\.nl/",22,[3498],[{"e":3499}],[{"v":3498}],[{"c":3499}],[{"check":"none","timeout":2000,"wv":3498}],{}],[1,"dji",0,"^https://(\\w+\\.)+dji\\.com/",22,[3500],[{"e":3501}],[{"e":3500}],[{"c":3502}],[{"cc":3503}],{}],[1,"doc-du-juriste",2,"^https?://(www\\.)?doc-du-juriste\\.com/",22,[3504],[{"e":3505}],[{"v":3505}],[{"c":3505},{"c":3506},{"c":3507},{"check":"none","optional":true,"wv":1079}],[{"cc":3508}],{}],[1,"doc24-ch",2,"^https?://(www\\.)?doc24\\.ch/",22,[],[{"e":3509}],[{"v":3509}],[{"c":3509}],[{"cc":3510}],{}],[1,"doktorabc",2,"^https?://(\\w+\\.)?doktorabc\\.com/",22,[3511],[{"e":3512}],[{"v":3512}],[{"c":3513},{"wv":3514},{"all":true,"optional":true,"k":3515},{"c":3516}],[{"cc":3517}],{}],[1,"dola",2,"^https?://(www\\.)?dola\\.com/",22,[3518],[{"e":3519}],[{"v":3519}],[{"c":3520}],[{"timeout":1000,"check":"none","wv":3518}],{}],[1,"dolphinfitness",2,"^https?://(www\\.)?dolphinfitness\\.co\\.uk/",22,[3521],[{"e":3522}],[{"v":3522}],[{"c":3523},{"wv":3524},{"k":3525},{"k":3526},{"k":3524},{"c":3527}],[{"e":3528},{"e":3529},{"e":3530}],{}],[1,"doz-pl",2,"^https?://(www\\.)?doz\\.pl/",10,[3531],[{"e":3531}],[{"v":3531}],[{"c":3532},{"wv":3533},{"all":true,"optional":true,"k":3534},{"c":3535}],[{"cc":289},{"cc":3536}],{}],[1,"dtu-findit",2,"^https?://findit\\.dtu\\.dk/",22,[],[{"e":3537}],[{"v":3537}],[{"if":{"e":3538},"then":[{"k":3538}]},{"c":3539}],[{"cc":3540},{"negated":true,"cc":3541}],{}],[1,"dwaalzin.nu",2,"^https?://(www\\.)?dwaalzin\\.nu/",22,[593],[{"e":3542}],[{"v":3542}],[{"c":3542}],[{"cc":1641}],{}],[1,"eastlink",2,"^https?://(www\\.)?eastlink\\.ca/",22,[],[{"e":3543}],[{"e":3544},{"negated":true,"cc":3545}],[{"timeout":10000,"wv":3546},{"k":3543},{"wv":3547},{"if":{"e":3548},"then":[{"k":3549}]},{"if":{"e":3550},"then":[{"k":3551}]},{"k":3544}],[],{}],[1,"ebay",0,"^https://(www\\.)?ebay\\.([.a-z]+)/",10,[3552],[{"e":3552}],[{"v":3552}],[{"c":3553},{"check":"none","timeout":2000,"optional":true,"wv":3552},{"if":{"v":3552},"then":[{"timeout":2000,"c":3553}]}],[],{}],[1,"ecosia",2,"^https://www\\.ecosia\\.org/",22,[3554],[{"e":3555}],[{"v":3555}],[{"c":3556}],[],{}],[1,"edebe",0,"^https?://plus\\.edebe\\.com/",22,[1926],[{"e":3557}],[{"v":3557}],[{"c":3558},{"wv":3559},{"if":{"e":3560},"then":[{"k":3560}]},{"c":3561}],[{"cc":3562}],{}],[1,"edpb-edps",2,"^https://(www\\.)?(edpb|edps)\\.europa\\.eu/",22,[3563],[{"e":3564}],[{"v":3563}],[{"c":3564}],[{"cc":3565}],{}],[1,"eduardolosilla.es",2,"^https?://(www\\.)?eduardolosilla\\.es/",22,[3566],[{"e":3566}],[{"v":3566}],[{"c":3567}],[{"check":"none","timeout":1000,"wv":3566}],{}],[1,"educastur-alojaweb",1,"^https?://alojaweb\\.educastur\\.es/",22,[3568],[{"e":3568}],[{"v":3568}],[{"h":3568}],[],{}],[1,"edumoov",2,"^https?://(www\\.)?edumoov\\.com/",10,[],[{"e":3569}],[{"v":3569}],[{"retry":10,"retryInterval":1000,"c":3569}],[{"timeout":2000,"check":"none","wv":3570}],{}],[1,"effenaar",2,"^https?://(www\\.)?effenaar\\.nl/",10,[],[{"e":3571}],[{"v":3571}],[{"c":3571}],[{"timeout":2000,"check":"none","wv":3571}],{}],[1,"ekd.de",2,"^https?://(\\w+\\.)?ekd\\.de/",22,[3572],[{"e":3573}],[{"v":3572}],[{"c":3573}],[{"cc":3574}],{}],[1,"elektro-material-ch",1,"^https?://(www\\.)?elektro-material\\.ch/",22,[3575],[{"e":3576}],[{"v":3577}],[{"h":3575}],[],{}],[1,"elsevier",2,"^https?://(\\w+\\.)?elsevier\\.(com|support)/",22,[3578],[{"e":3579}],[{"v":3579}],[{"if":{"e":3580},"then":[{"retry":3,"retryInterval":1000,"c":3580}],"else":[{"retry":3,"retryInterval":1000,"c":3581},{"timeout":10000,"wv":2534},{"all":true,"optional":true,"c":2536},{"timeout":5000,"c":2537}]},{"check":"none","timeout":10000,"wv":3582}],[{"cc":2538}],{}],[1,"eltax-lta-go-jp",2,"^https://(?:[^/]+\\.)?eltax\\.lta\\.go\\.jp/",22,[3583],[{"e":3584}],[{"v":3584}],[{"c":3584}],[],{}],[1,"emr-ch",2,"^https?://(www\\.)?(emr|emfeedback)\\.ch/",22,[3585],[{"e":3586}],[{"v":3585}],[{"all":true,"optional":true,"k":3587},{"retry":3,"retryInterval":500,"c":3586}],[{"cc":3588}],{}],[1,"endeavorhealth",2,"^https?://(www\\.)?endeavorhealth\\.org/",22,[3589],[{"e":3590}],[{"v":3590}],[{"retry":2,"retryInterval":1000,"c":3591}],[{"check":"none","timeout":2000,"wv":3590}],{}],[1,"endocrine.org",2,"^https?://(www\\.)?endocrine\\.org/",22,[],[{"e":3592}],[{"v":3593}],[{"c":3593}],[{"timeout":1000,"check":"none","wv":3592}],{}],[1,"eneba",0,"^https?://(www\\.)?eneba\\.com/",10,[3594],[{"e":3595}],[{"v":3595}],[{"c":3596},{"timeout":2000,"optional":true,"wv":3597},{"if":{"check":"none","v":3597},"then":[{"k":3596}]},{"wv":3597},{"all":true,"optional":true,"k":3598},{"c":3599}],[{"wait":500},{"cc":3600}],{}],[1,"england.nhs.uk",2,"^https?://(www\\.)?england\\.nhs\\.uk/",22,[3601],[{"e":3602}],[{"v":3601}],[{"c":3602},{"wv":527},{"if":{"e":3603},"then":[{"all":true,"k":3603}]},{"c":529}],[{"cc":3604}],{}],[1,"ensembleartsphilly",2,"^https?://(\\w+\\.)?ensembleartsphilly\\.org/",22,[3605],[{"e":3606}],[{"v":3607}],[{"c":3606}],[{"cc":3608}],{}],[1,"eon.pl",2,"^https?://(\\w+\\.)?eon\\.pl/",22,[3609],[{"e":3610}],[{"v":3609}],[{"c":3611},{"wv":3612},{"optional":true,"k":3613},{"k":3614}],[{"cc":3615}],{}],[1,"epidemicsound.com",2,"^https?://(\\w+\\.)?epidemicsound\\.com/",22,[3616],[{"e":3617}],[{"v":3618}],[{"w":2537},{"c":3618},{"wv":2534},{"all":true,"optional":true,"k":3619},{"c":2537},{"check":"none","wv":3618}],[{"cc":2538}],{}],[1,"eplaque",2,"^https?://(www\\.)?eplaque\\.fr/",22,[3620],[{"e":3621}],[{"v":3620}],[{"c":3622}],[{"cc":3623}],{}],[1,"erli-pl",2,"^https?://(\\w+\\.)?erli\\.pl/",22,[],[{"e":3624}],[{"v":3624}],[{"c":3625},{"c":3626}],[{"check":"none","timeout":2000,"wv":3624}],{}],[1,"eroticiracconti-it",1,"^https?://(www\\.)?eroticiracconti\\.it/",22,[3627],[{"e":3628}],[{"v":3629}],[{"h":3627}],[],{}],[1,"ersatzteile-24",2,"^https?://(www\\.)?ersatzteile-24\\.com/",22,[3630],[{"e":3631}],[{"v":3632}],[{"retry":5,"retryInterval":1000,"c":3633},{"wv":3634},{"k":3634},{"k":3631}],[{"cc":3635},{"cc":3636}],{}],[1,"escaparium.ca",2,"^https://(www\\.)?escaparium\\.ca/",22,[],[{"e":3637}],[{"v":3638}],[{"c":3639},{"c":3640}],[{"cc":3641}],{}],[1,"escorteintime",2,"^https?://(www\\.)?escorteintime\\.com/",22,[3642],[{"e":3642}],[{"v":3642}],[{"c":3643},{"c":3644}],[{"check":"none","timeout":2000,"wv":3642}],{}],[1,"espace-personnel.agirc-arrco.fr",2,"^https://espace-personnel\\.agirc-arrco\\.fr/",22,[3645],[{"e":3646}],[{"v":3646}],[{"c":3647}],[],{}],[1,"europa-eu",2,"^https://([a-z0-9.-]*\\.)?europa\\.eu/",22,[3648],[{"e":3648}],[{"v":3648}],[{"c":3649}],[{"cc":3650}],{}],[1,"eventfrog",2,"^https?://(www\\.)?eventfrog\\.(ch|de|at)/",22,[3651],[{"e":3652}],[{"v":3653}],[{"wv":3652},{"wait":500},{"k":3652}],[{"cc":3654}],{}],[1,"evium.de",2,"^https://(www\\.)?evium\\.de/",22,[3655],[{"e":3655}],[{"v":3655}],[{"c":3656},{"check":"none","timeout":2000,"wv":3655}],[],{}],[1,"evozen.fr",2,"^https?://(\\w+\\.)?evozen\\.fr/",22,[3657],[{"e":3658}],[{"v":3657}],[{"c":3659}],[],{}],[1,"extra-com",0,"^https://(www\\.)?extra\\.com/",22,[3660,3661],[{"e":3660}],[{"v":3660}],[{"c":3662},{"wv":3663},{"if":{"e":3664},"then":[{"all":true,"k":3664}]},{"k":3663},{"check":"none","timeout":5000,"wv":3660}],[{"cc":1714}],{}],[1,"facebook",2,"^https://(www\\.)?facebook\\.com/",22,[],[{"e":3665}],[{"v":3665}],[{"wait":500},{"retry":3,"retryInterval":500,"c":3665},{"check":"none","wv":3666}],[],{}],[1,"facebook-mobile",2,"^https://(m|mbasic)\\.facebook\\.com/",22,[1726],[{"e":1726}],[{"v":1726}],[{"c":3667},{"check":"none","wv":1726}],[],{}],[1,"fascicolosanitario-lombardia",0,"^https?://(\\w+\\.)?fascicolosanitario\\.regione\\.lombardia\\.it/",22,[680],[{"e":3668}],[{"v":3669}],[{"c":3670}],[{"cc":3671}],{}],[1,"fawesome.tv",2,"^https?://(www\\.)?fawesome\\.tv/",22,[],[{"e":3672}],[{"check":"any","v":3673}],[{"c":3672}],[{"check":"none","v":3672}],{}],[1,"fc2",1,"^https?://([\\w-]+\\.)?fc2\\.com/",22,[3674],[{"e":3675}],[{"v":3675}],[{"h":3674}],[],{}],[1,"fellow.pl",2,"^https?://(\\w+\\.)?(fellow|fll)\\.pl/",22,[],[{"e":3676}],[{"v":3676}],[{"c":3677}],[],{}],[1,"fepblue.org",2,"^https?://(www\\.)?fepblue\\.org/",22,[3678],[{"e":3679}],[{"v":3680}],[{"c":3679}],[{"check":"none","timeout":2000,"wv":3679}],{}],[1,"fideuram",2,"^https?://(www\\.)?fideuram\\.it/",22,[3681],[{"e":3682}],[{"v":3682}],[{"c":3682}],[{"cc":3683}],{}],[1,"fis-data-exchange",2,"^https://services\\.dataexchange\\.fiscloudservices\\.com/",22,[3684],[{"e":3685}],[{"v":3685}],[{"c":3685}],[{"cc":3686}],{}],[1,"flinders-edu-au",2,"^https?://(\\w+\\.)?flinders\\.edu\\.au/",22,[],[{"e":3687}],[{"v":3687}],[{"c":3687}],[{"timeout":2000,"check":"none","wv":3687}],{}],[1,"florisvanbommel",2,"^https?://(\\w+\\.)?florisvanbommel\\.com/",22,[3688],[{"e":3689}],[{"v":3689}],[{"c":3689}],[{"cc":3690}],{}],[1,"fn-se",2,"^https?://(www\\.)?fn\\.se/",22,[2070],[{"e":3691}],[{"v":3692}],[{"c":3693},{"wv":3694},{"k":3694}],[{"cc":3695}],{}],[1,"fod-fujitv",2,"^https?://fod\\.fujitv\\.co\\.jp/",22,[3696],[{"v":3697}],[{"v":3696}],[{"c":3697}],[{"cc":3698}],{}],[1,"fondationbeyeler",2,"^https?://(www\\.)?fondationbeyeler\\.ch/",10,[],[{"e":3699}],[{"v":3700},{"e":3699}],[{"all":true,"optional":true,"k":3701},{"c":3700}],[{"timeout":2000,"check":"none","wv":3699}],{}],[1,"fondoest.it",2,"^https?://(www\\.)?fondoest\\.it/",22,[3702],[{"e":3703}],[{"v":3704}],[{"c":3704},{"c":3705}],[{"cc":3706}],{}],[1,"fonts.google.com",2,"^https?://fonts\\.google\\.com/",22,[3707],[{"e":3708}],[{"v":3707}],[{"c":3709}],[{"check":"none","timeout":2000,"wv":3707}],{}],[1,"fora.se",2,"^https?://(\\w+\\.)?fora\\.se/",22,[3710],[{"e":3711}],[{"v":3712}],[{"c":3711}],[{"cc":3713}],{}],[1,"forsakringskassan.se",2,"^https?://(\\w+\\.)?forsakringskassan\\.se/",22,[3714],[{"e":3715}],[{"v":3715}],[{"c":3716}],[{"cc":3717}],{}],[1,"foto-erhardt",2,"^https?://(www\\.)?foto-erhardt\\.(de|com|fr)/",22,[],[{"e":3718}],[{"v":3719}],[{"c":3718},{"c":3720}],[{"cc":3721}],{}],[1,"fpl-com",2,"^https?://(www\\.)?(fpl|fplhome)\\.com/",22,[3722],[{"e":3722}],[{"v":3722}],[{"c":3723}],[{"check":"none","v":3722}],{}],[1,"fuegodevida",1,"^https?://(www\\.)?fuegodevida\\.com/",22,[50],[{"e":3724}],[{"v":50}],[{"h":50}],[],{}],[1,"fuqer",2,"^https?://(\\w+\\.)?fuqer\\.com/",22,[3725],[{"e":3726}],[{"v":3726}],[{"retry":10,"retryInterval":500,"c":3726}],[{"cc":3727}],{}],[1,"futoncompany",2,"^https?://(\\w+\\.)?futoncompany\\.co\\.uk/",22,[3728],[{"e":3728}],[{"v":3728}],[{"c":3729},{"wv":3730},{"all":true,"optional":true,"k":3731},{"k":3732}],[{"wait":1500},{"cc":3733}],{}],[1,"futurabolzano.it",1,"^https?://(www\\.)?futurabolzano\\.it/",22,[3734],[{"e":3734}],[{"v":3734}],[{"h":3734}],[{"check":"none","v":3734}],{}],[1,"gamefound-com",1,"^https://(www\\.)?gamefound\\.com/",22,[3735],[{"e":3736}],[{"v":3737}],[{"h":3735}],[],{}],[1,"gays-cruising",2,"^https?://([\\w-]+\\.)?gays-cruising\\.com/",22,[3738],[{"e":3739}],[{"v":3738}],[{"c":3740},{"wv":3741},{"all":true,"optional":true,"k":3742},{"k":3743}],[{"cc":3744}],{}],[1,"geni.com",1,"^https://(www\\.)?geni\\.com/",22,[3745],[{"e":3745}],[{"v":3745}],[{"h":3745}],[],{}],[1,"ggzstandaarden.nl",2,"^https?://(www\\.)?ggzstandaarden\\.nl/",22,[1388],[{"e":3746}],[{"v":3746}],[{"c":3746}],[{"cc":3747}],{}],[1,"givedirectly",2,"^https?://(www\\.)?givedirectly\\.org/",22,[3748],[{"e":3748}],[{"v":3748}],[{"retry":3,"c":3749}],[{"check":"none","wv":3748}],{}],[1,"gjerrigknark",2,"^https?://(\\w+\\.)?gjerrigknark\\.com/",10,[3750],[{"e":3750}],[{"v":3750}],[{"c":3751},{"c":3752}],[{"cc":3753}],{}],[1,"gla.ac.uk",2,"^https?://(\\w+\\.)?gla\\.ac\\.uk/",22,[3754],[{"e":3755}],[{"v":3755}],[{"c":3756},{"k":3757},{"k":3758}],[{"cc":3759},{"cc":3760},{"cc":3761}],{}],[1,"glastonburyfestivals",0,"^https://(\\w+\\.)?glastonburyfestivals\\.co\\.uk/",22,[3762],[{"e":3763}],[{"v":3763}],[{"c":3764}],[],{}],[1,"glavcom.ua",2,"^https?://(\\w+\\.)?glavcom\\.ua/",22,[3765],[{"v":3766}],[{"v":3765}],[{"c":3767}],[{"cc":3768}],{}],[1,"gleeden",2,"^https?://(\\w+\\.)?gleeden\\.com/",22,[3769],[{"e":3770}],[{"v":3771}],[{"c":3772},{"check":"none","wv":3771}],[{"check":"none","v":3771}],{}],[1,"gnoccaforum",2,"^https?://(www\\.)?gnoccaforum\\.com/",22,[1926],[{"e":3773}],[{"v":1926}],[{"c":3774}],[{"check":"none","timeout":2000,"wv":1926}],{}],[1,"gobiernodecanarias",2,"^https?://(\\w+\\.)?(gobiernodecanarias\\.org|gobcan\\.net)/",22,[3775],[{"e":3776}],[{"v":3775}],[{"c":3777},{"wv":3776},{"optional":true,"k":3778},{"c":3779}],[{"cc":3780}],{}],[1,"gov-pl-cookies-info",1,"^https?://([\\w-]+\\.)*gov\\.pl/",22,[3781],[{"e":3782}],[{"v":3783}],[{"h":3781}],[],{}],[1,"greatschools",2,"^https?://(www\\.)?greatschools\\.org/",22,[3784],[{"e":3785}],[{"v":3784}],[{"c":3785}],[{"cc":3786}],{}],[1,"greengo",2,"^https?://(www\\.)?greengo\\.voyage/",10,[],[{"e":3787}],[{"v":3787}],[{"c":3787}],[{"timeout":2000,"check":"none","wv":3788}],{}],[1,"groupama.fr",2,"^https?://(www\\.)?groupama\\.fr/",22,[3789],[{"e":3790}],[{"v":3789}],[{"timeout":10000,"c":3791}],[{"cc":3792}],{}],[1,"gsmpunt.nl",2,"^https?://(\\w+\\.)?gsmpunt\\.nl/",22,[3793],[{"e":3794}],[{"v":3795}],[{"c":3794},{"wv":3796},{"all":true,"optional":true,"k":3797},{"k":3796}],[{"cc":3798}],{}],[1,"gujaratsamachar",2,"^https://(\\w+\\.)?gujaratsamachar\\.com/",22,[3799],[{"v":3799}],[{"v":3799}],[{"all":true,"optional":true,"k":3800},{"k":3801},{"check":"none","wv":3799}],[{"cc":3802}],{}],[1,"gundam-base-entry",2,"^https://(www\\.)?gundam-base-entry\\.net/",22,[3803],[{"e":3804}],[{"v":3804}],[{"c":3804},{"c":3805},{"check":"none","wv":3803}],[{"cc":3806}],{}],[1,"hamradio.com",1,"^https?://(www\\.)?hamradio\\.com/",22,[3383],[{"e":3807}],[{"v":3383}],[{"h":3383}],[],{}],[1,"head-fi",2,"^https?://(www\\.)?head-fi\\.org/",22,[3808],[{"e":3809}],[{"v":3808}],[{"c":3809}],[{"timeout":1000,"check":"none","wv":3808}],{}],[1,"hearst-us",1,"^https://(www\\.)?(menshealth|womenshealthmag|cosmopolitan|esquire|elle|elledecor|harpersbazaar|goodhousekeeping|popularmechanics|caranddriver|delish|veranda|roadandtrack|bestproducts|countryliving|housebeautiful|bicycling|biography|pitchfork|prevention|runnersworld|thepioneerwoman|townandcountrymag|seventeen|oprahdaily|womansday|redbookmag|autoweek)\\.com/",10,[3810],[{"e":3810}],[{"check":"any","v":3810}],[{"h":3810}],[{"check":"none","v":3810}],{}],[1,"heerlijkehuisjes",2,"^https?://(\\w+\\.)?heerlijkehuisjes\\.nl/",22,[3811],[{"e":3812}],[{"v":3812}],[{"c":3813},{"wv":3814},{"all":true,"optional":true,"k":3815},{"c":3816}],[{"cc":3817}],{}],[1,"hemsol.se",2,"^https?://(\\w+\\.)?hemsol\\.se/",22,[3818],[{"e":3819}],[{"v":3820}],[{"c":3821},{"wv":3819},{"all":true,"optional":true,"k":3822},{"c":3819}],[{"cc":3823}],{}],[1,"hikvision.com",1,"^https?://(\\w+\\.)?hikvision\\.com/",10,[],[{"e":3824},{"negated":true,"e":3825}],[{"v":3826}],[{"h":3826}],[],{}],[1,"historiskatlas.dk",1,"^https?://(www\\.)?historiskatlas\\.dk/",22,[3827],[{"e":3827}],[{"v":3827}],[{"h":3827}],[{"check":"none","v":3827}],{}],[1,"hmi-basen.dk",2,"^https?://(www\\.)?hmi-basen\\.dk/",22,[3255],[{"e":3828}],[{"v":3255}],[{"c":3828}],[],{}],[1,"hsbc-au",2,"^https://(www\\.)?hsbc\\.com\\.au/",22,[3829],[{"e":3830}],[{"v":3830}],[{"c":3831}],[{"check":"none","timeout":3000,"wv":3830}],{}],[1,"huawei-cookie-notice",2,"^https?://consumer\\.huawei\\.com/",22,[3832],[{"e":3833}],[{"v":3832}],[{"c":3833}],[],{}],[1,"human-ua",2,"^https?://([\\w-]+\\.)?human\\.ua/",22,[],[{"e":3834}],[{"v":3834}],[{"c":3835},{"check":"none","wv":3834}],[],{}],[1,"hyrabostad.se",2,"^https?://(www\\.)?hyrabostad\\.se/",22,[2801],[{"e":3836}],[{"v":3836}],[{"c":3837},{"wv":3838},{"if":{"e":3839},"then":[{"k":3839}]},{"retry":3,"retryInterval":400,"c":3840}],[{"check":"none","v":3841}],{}],[1,"ibanez",2,"^https?://www\\.ibanez\\.com/",22,[3842],[{"e":3843}],[{"v":3844}],[{"c":3843}],[{"cc":3845}],{}],[1,"icom-co-jp",1,"^https?://(www\\.)?icom\\.co\\.jp/",22,[3846],[{"e":3847}],[{"v":3848}],[{"h":2070}],[{"check":"none","v":2070}],{}],[1,"idoctors.it",2,"^https?://(www\\.)?idoctors\\.it/",22,[3849,3850],[{"e":3849}],[{"v":3849}],[{"c":3851},{"wv":3850},{"if":{"e":3852},"then":[{"k":3853}]},{"retry":3,"retryInterval":500,"c":3854}],[{"cc":3690}],{}],[1,"ign.es",1,"^https?://(www\\.)?ign\\.es/",22,[3855],[{"e":3856}],[{"v":3855}],[{"h":3855}],[{"check":"none","v":3855}],{}],[1,"ihk-muenchen.de",2,"^https?://(\\w+\\.)?ihk-muenchen\\.de/",22,[50],[{"e":3857}],[{"v":50}],[{"c":3857}],[{"cc":3858}],{}],[1,"iisvaldagno",1,"^https?://(www\\.)?iisvaldagno\\.it/",22,[3859],[{"e":3860}],[{"v":3859}],[{"h":3859}],[{"check":"none","v":3859}],{}],[1,"imdb",0,"^https://(www\\.)?(m\\.)?imdb.com/",22,[3861],[{"e":3861}],[{"v":3861}],[{"c":3862}],[],{}],[1,"ing-de",0,"^https://(\\w+\\.)?ing\\.de/",10,[],[{"exists":["ing-cc-manager","ing-cc-dialog-level0"]}],[{"exists":["ing-cc-manager[is-open]","ing-cc-dialog-level0",".cc-l0__button__more"]}],[{"waitForThenClick":["ing-cc-manager","ing-cc-dialog-level0",".cc-l0__button__more"]}],[],{}],[1,"ing-nl",2,"^https://([a-z0-9-]+\\.)?ing\\.nl/",22,[],[{"exists":["ing-app-open-page","#cookieDialog","ing-feat-cookie-dialog-nl"]}],[{"visible":["ing-app-open-page","#cookieDialog","ing-feat-cookie-dialog-nl","ing-feat-global-cookie-preference","cookie-preference-main","[data-testid=reject]"]}],[{"waitForThenClick":["ing-app-open-page","#cookieDialog","ing-feat-cookie-dialog-nl","ing-feat-global-cookie-preference","cookie-preference-main","[data-testid=reject]"]}],[{"cc":3863}],{}],[1,"instagram",2,"^https://www\\.instagram\\.com/",22,[],[{"e":3864}],[{"v":3864}],[{"c":3865},{"wait":2000}],[],{}],[1,"instagram-help-center",2,"^https://(help|about|privacycenter)\\.instagram\\.com/",22,[],[{"e":3866}],[{"v":3866}],[{"c":3866},{"timeout":5000,"w":3867},{"if":{"e":3868},"then":[{"all":true,"k":3868}]},{"c":3869},{"check":"none","wv":3870}],[],{}],[1,"intesasanpaolo",2,"^https?://(\\w+\\.)?intesasanpaolo\\.com/",22,[3871],[{"e":3872}],[{"v":3872}],[{"c":3872}],[{"cc":3873},{"negated":true,"cc":3874}],{}],[1,"io.no",0,"^https?://([a-z0-9-]+\\.)?io\\.no/",22,[3875],[{"e":3876}],[{"v":3875}],[{"c":3876}],[{"check":"none","timeout":1000,"wv":3875}],{}],[1,"ipkobiznes.pl",2,"^https?://(www\\.)?ipkobiznes\\.pl/",22,[3877],[{"e":3877}],[{"v":3877}],[{"c":3878}],[{"cc":3879}],{}],[1,"isidewith.com",2,"^https?://(\\w+\\.)?isidewith\\.com/",22,[],[{"e":3880}],[{"v":3880}],[{"c":3881},{"check":"none","timeout":2000,"wv":3880}],[{"check":"none","v":3880}],{}],[2,"istore.co.za",1,"^https?://(www\\.)?istore(preowned)?\\.co\\.za/",22,[409],[{"e":409}],[{"v":409}],[{"h":409},{"optional":true,"h":3882},{"removeClass":"no-scroll","selector":"body","optional":true}],[],{}],[1,"itopvpn.com",1,"^https://(www\\.)?itopvpn.com/",22,[],[{"e":3883}],[{"e":3883}],[{"h":3883}],[],{}],[1,"iubenda-rti",2,"^https?://([\\w-]+\\.)*(mediaset\\.it|meteo\\.it|wittytv\\.it|today\\.it|milanotoday\\.it|romatoday\\.it|padovaoggi\\.it|bolognatoday\\.it|torinotoday\\.it|genovatoday\\.it|trevisotoday\\.it)/",10,[1490],[{"e":3884}],[{"v":3884}],[{"c":3884},{"c":3885}],[],{}],[1,"iworks-footer-notice",2,"^https?://(www\\.)?prorankingi\\.pl/",22,[3886],[{"e":3886}],[{"v":3886},{"negated":true,"cc":3887}],[{"timeout":15000,"optional":true,"w":3888},{"retry":3,"retryInterval":1000,"c":3889}],[{"cc":3887}],{}],[1,"jetpens",2,"^https?://(www\\.)?jetpens\\.com/",22,[3890],[{"e":3891}],[{"v":3890}],[{"c":3892},{"wv":3893},{"all":true,"optional":true,"k":3894},{"k":3895},{"check":"none","timeout":2000,"wv":3890}],[],{}],[1,"jne-co-id",1,"^https?://(www\\.)?jne\\.co\\.id/",22,[3896],[{"e":3897}],[{"v":3896}],[{"h":3896}],[{"check":"none","v":3896}],{}],[1,"jobbland",2,"^https?://(\\w+\\.)?(jobbland|jobbsafari)\\.se/",22,[3898],[{"e":3899}],[{"v":3899}],[{"c":3900},{"w":3901},{"all":true,"optional":true,"k":3902},{"c":3903}],[{"check":"none","timeout":2000,"wv":3899}],{}],[1,"jobtoday",2,"^https?://(www\\.)?jobtoday\\.com/",22,[],[{"e":3904}],[{"v":3904}],[{"c":3905},{"wv":3906},{"all":true,"optional":true,"k":3907},{"c":3908}],[{"cc":3909}],{}],[1,"jurahilfe-de",2,"^https?://(\\w+\\.)?jurahilfe\\.de/",22,[3910],[{"e":3911}],[{"v":3911}],[{"all":true,"optional":true,"k":3912},{"c":3913}],[{"cc":3914},{"cc":3915},{"cc":3916}],{}],[1,"justgiving.com",2,"^https://(?:[a-z0-9-]+\\.)?justgiving\\.com/",22,[3917],[{"any":[{"e":3917},{"e":3918}]}],[{"v":3917},{"e":3919}],[{"c":3919}],[{"wait":500},{"cc":3920}],{}],[1,"justwatch.com",2,"^https?://(\\w+\\.)?justwatch\\.com/",22,[3921],[{"e":3922}],[{"v":3922}],[{"k":3923},{"c":3924},{"all":true,"c":3925},{"all":true,"optional":true,"k":3926},{"wv":3927},{"k":3927}],[],{}],[1,"juzaphoto",2,"^https?://(\\w+\\.)?juzaphoto\\.com/",22,[3928],[{"e":3928}],[{"v":3928}],[{"c":3929}],[{"cc":3930}],{}],[1,"kadokawa-ascii",1,"^https?://(weekly\\.ascii|mobileascii)\\.jp/",22,[3931],[{"e":3931}],[{"e":3931}],[{"h":3931}],[{"check":"none","v":3931}],{}],[1,"kaggle",2,"^https?://(www\\.)?kaggle\\.com/",22,[],[{"e":3932}],[{"v":3932}],[{"c":3933}],[{"cc":3934}],{}],[1,"kaluga-poisk-ru",1,"^https?://(www\\.)?kaluga-poisk\\.ru/",22,[3935],[{"e":3936}],[{"v":3937}],[{"h":3935}],[],{}],[1,"kanopy",2,"^https?://(www\\.)?kanopy\\.com/",22,[],[{"e":3938}],[{"v":3938}],[{"if":{"e":3939},"then":[{"c":3939}],"else":[{"c":3940}]},{"wv":3941},{"if":{"e":3942},"then":[{"k":3942}]},{"if":{"e":3943},"then":[{"k":3943}]},{"if":{"e":3944},"then":[{"k":3944}]},{"k":3941}],[],{}],[1,"kartverket",0,"^https?://([a-z0-9-]+\\.)?kartverket\\.no/",22,[3945],[{"e":3946}],[{"v":3946}],[{"c":3946},{"wv":3947},{"optional":true,"k":3948},{"k":3947}],[{"check":"none","timeout":1000,"wv":3947}],{}],[1,"kathmandu-nl",2,"^https?://(www\\.)?kathmandu\\.nl/",10,[],[{"e":3949}],[{"v":3950}],[{"c":3949}],[{"timeout":2000,"check":"none","wv":3951}],{}],[1,"kglakademi.dk",2,"^https?://(\\w+\\.)?kglakademi\\.dk/",22,[],[{"e":3952}],[{"v":3953}],[{"all":true,"optional":true,"k":3954},{"c":3955}],[{"cc":3956}],{}],[1,"kickstarter.com",2,"^https?://(www\\.)?kickstarter\\.com/",22,[3957],[{"e":3958}],[{"v":3958}],[{"c":3959}],[{"check":"none","v":3958}],{}],[1,"kingrecords-co-jp",2,"^https?://(?:[^/]+\\.)?kingrecords\\.co\\.jp/",22,[3960],[{"e":3961}],[{"v":3961}],[{"timeout":10000,"optional":true,"w":3962},{"c":3961},{"if":{"v":3963},"then":[{"wait":1000},{"k":3961}]},{"check":"none","timeout":5000,"wv":3963}],[{"cc":3964}],{}],[1,"kiwi.com",2,"^https?://(www\\.)?kiwi\\.com/",10,[137],[{"e":3965}],[{"v":3966}],[{"retry":5,"retryInterval":1000,"c":3967}],[{"check":"none","timeout":3000,"wv":3966},{"cc":3968}],{}],[1,"kiwico",2,"^https?://(www\\.)?kiwico\\.com/",10,[3969],[{"e":3970}],[{"v":3971}],[{"c":3970},{"c":3972},{"check":"none","timeout":3000,"wv":3973},{"c":3974}],[{"check":"none","timeout":3000,"wv":3969}],{}],[1,"klimatabelle.com",2,"^https?://(www\\.)?klimatabelle\\.com/",22,[1010],[{"e":3975}],[{"v":3975}],[{"c":3975}],[{"cc":3976}],{}],[1,"kredittbanken",2,"^https?://(www\\.)?kredittbanken\\.no/",22,[3977],[{"exists":["kb-cookie-consent-dialog","#decline-all"]}],[{"visible":["kb-cookie-consent-dialog","dialog[open]"]}],[{"waitForThenClick":["kb-cookie-consent-dialog","#decline-all"],"retry":10,"retryInterval":500}],[{"cc":3978},{"waitForVisible":["kb-cookie-consent-dialog","dialog"],"check":"none","timeout":2000}],{}],[1,"kuendigung.org",1,"^https?://(www\\.)?kuendigung\\.org/",22,[3979],[{"e":3980}],[{"v":3979}],[{"h":3979}],[{"check":"none","v":3979}],{}],[1,"kupujemprodajem",1,"^https?://(www\\.)?kupujemprodajem\\.com/",22,[3981],[{"e":3981}],[{"v":3981}],[{"h":3981}],[],{}],[1,"la-becanerie",2,"^https://(www\\.)?la-becanerie\\.com/",22,[3982],[{"e":3983}],[{"v":3984}],[{"c":3985}],[{"cc":3986}],{}],[1,"lacoccinelle",2,"^https?://(\\w+\\.)?lacoccinelle\\.net/",22,[2001],[{"e":2001}],[{"check":"any","v":3987}],[{"if":{"e":2003},"then":[{"all":true,"retry":3,"c":2007},{"c":3988},{"timeout":5000,"optional":true,"c":3989}],"else":[{"c":3990},{"c":3991},{"check":"none","timeout":1500,"optional":true,"wv":2017},{"if":{"check":"any","v":3992},"then":[{"all":true,"k":3992},{"check":"none","timeout":5000,"wv":2017}]}]}],[{"check":"none","v":3987}],{}],[1,"lantmateriet",2,"^https?://(www\\.)?lantmateriet\\.se/",22,[3993],[{"e":3994}],[{"v":3995}],[{"c":3994}],[{"cc":3996}],{}],[1,"lastdodo",2,"^https?://(www\\.)?lastdodo\\.(nl|com|de|fr)/",22,[],[{"e":3997}],[{"v":3998}],[{"c":3999},{"wv":4000},{"all":true,"optional":true,"k":4001},{"c":4002}],[],{}],[1,"latinka",0,"^https?://(\\w+\\.)?latinka\\.com\\.pe/",22,[4003],[{"e":4003}],[{"v":4003}],[{"c":4004},{"check":"none","wv":4003}],[{"cc":4005}],{}],[3,"latrobe.edu.au",1,"^https?://(\\w+\\.)?latrobe\\.edu\\.au/",10,[4006],[{"e":4007}],[{"v":4006}],[{"h":4006},{"stylesheet":"body.gdpr-on #header { top: 0 !important; } body.vi #header #gdpr ~ #global-search-button, body.vi #header #gdpr ~ #global-search-button + label { top: 1.25rem; bottom: auto; }","stylesheetId":"latrobe-gdpr-layout"}],[],{}],[1,"le-livre.fr",1,"^https?://(www\\.)?le-livre\\.fr/",22,[4008],[{"e":4009}],[{"v":4008}],[{"h":4008}],[{"check":"none","v":4008}],{}],[1,"leafly",1,"^https://(www\\.)?leafly\\.com/",22,[],[{"e":4010}],[{"v":4010}],[{"h":4010}],[],{}],[1,"leetchi",2,"^https?://(www\\.)?leetchi\\.com/",22,[],[{"e":4011}],[{"v":4012}],[{"c":4012},{"timeout":3000,"check":"none","wv":4012}],[{"cc":4013}],{}],[1,"legislation-gov-uk",2,"^https?://(\\w+\\.)?legislation\\.gov\\.uk/",22,[4014],[{"e":4015}],[{"v":4015}],[{"c":4015},{"timeout":3000,"optional":true,"c":4016}],[{"cc":4017}],{}],[1,"lego",2,"^https?://(www\\.)?lego\\.com/",22,[4018],[{"any":[{"e":4019},{"e":4020}]}],[{"any":[{"v":4019},{"v":4020}]}],[{"any":[{"cc":4021},{"timeout":3000,"wv":4020}],"optional":true},{"check":"none","timeout":120000,"wv":4020},{"c":4019},{"any":[{"cc":4021},{"timeout":3000,"wv":4020}],"optional":true},{"if":{"v":4020},"then":[{"check":"none","timeout":120000,"wv":4020},{"timeout":5000,"c":4019}],"optional":true}],[{"cc":4022}],{}],[1,"lendable",2,"^https?://([\\w-]+\\.)?lendable\\.co\\.uk/",22,[4023],[{"e":4024}],[{"v":4023}],[{"c":4024},{"any":[{"timeout":2000,"wv":4025},{"k":4024}]},{"c":4025},{"check":"none","wv":4023}],[{"cc":656}],{}],[1,"lenta.ru",0,"^https?://(\\w+\\.)?lenta\\.ru/",22,[866],[{"e":867}],[{"v":869}],[{"c":867}],[{"cc":870}],{}],[1,"lethpolytech",2,"^https?://(www\\.)?lethpolytech\\.ca/",10,[],[{"e":4026}],[{"v":4026}],[{"wv":4026},{"eval":"EVAL_LETHPOLYTECH_DECLINE"},{"check":"none","timeout":3000,"wv":3921}],[{"cc":4027}],{}],[1,"leukhuis-nl",1,"^https?://(www\\.)?leukhuis\\.nl/",22,[2715],[{"e":4028}],[{"v":2715}],[{"h":2715}],[{"check":"none","v":2715}],{}],[1,"lexbase.se",1,"^https?://(www\\.)?lexbase\\.se/",22,[4029],[{"e":4030}],[{"v":4029}],[{"h":4029}],[{"check":"none","v":4029}],{}],[1,"lezenvoordelijst.nl",0,"^https?://(www\\.)?lezenvoordelijst\\.nl/",10,[4031,4032],[{"e":4033}],[{"v":4034}],[{"c":4035}],[{"cc":4036}],{}],[1,"libris.nl",2,"^https?://(www\\.)?libris\\.nl/",22,[4037],[{"e":4038}],[{"v":4038}],[{"if":{"e":4039},"then":[{"all":true,"k":4039}]},{"c":4038}],[{"cc":4040}],{}],[1,"librus",2,"^https?://([a-z0-9-]+\\.)?librus\\.pl/",22,[4041],[{"e":4042}],[{"v":4042}],[{"c":4042},{"w":4043},{"if":{"e":4044},"then":[{"all":true,"k":4044}]},{"c":4045}],[{"check":"none","timeout":2000,"wv":4046}],{}],[1,"lieder.net",2,"^https?://(www\\.)?lieder\\.net/",22,[4047],[{"e":4048}],[{"v":4049}],[{"c":4048}],[{"cc":4050}],{}],[1,"livejasmin",2,"^https?://(www\\.|m\\.)?livejasmin\\.com/",10,[],[{"e":4051}],[{"check":"any","v":4052}],[{"if":{"e":4053},"then":[{"retry":10,"retryInterval":1000,"c":4053},{"wv":4054},{"all":true,"optional":true,"k":4055},{"c":4056}],"else":[{"retry":10,"retryInterval":1000,"c":4057},{"timeout":10000,"wv":4058},{"all":true,"optional":true,"k":4059},{"c":4058}]}],[{"timeout":2000,"check":"none","wv":4060}],{}],[1,"livelo",2,"^https?://(www\\.)?livelo\\.com\\.br/",22,[4061],[{"e":4062}],[{"v":4062}],[{"c":4062},{"wv":4063},{"all":true,"optional":true,"k":4064},{"c":4065}],[{"cc":4066}],{}],[1,"livsmedelsverket",2,"^https?://(\\w+\\.)?livsmedelsverket\\.se/",22,[50],[{"e":4067}],[{"v":4068}],[{"c":4067},{"wv":4069},{"all":true,"optional":true,"k":4070},{"k":4071}],[{"cc":4072}],{}],[1,"loescher",2,"^https?://([a-z0-9-]+\\.)?loescher\\.it/",22,[],[{"e":4073}],[{"v":4073}],[{"c":4074},{"wv":4075},{"all":true,"optional":true,"k":4076},{"k":4077}],[{"cc":4078}],{}],[1,"lucozade.com",2,"^https://(www\\.)?lucozade\\.com/",22,[3546,4079],[{"e":3546}],[{"v":3546}],[{"c":4080}],[{"cc":4081}],{}],[1,"lucrin",2,"^https?://(www\\.)?lucrin\\.(com|com\\.au|co\\.uk|ca|ch|de|es|fr|it)/",22,[4082,4083],[{"e":4084}],[{"v":409}],[{"c":4084},{"wv":4085},{"all":true,"optional":true,"k":4086},{"c":4085}],[{"cc":4087}],{}],[1,"luxmed",2,"^https?://([a-z0-9-]+\\.)?luxmed\\.pl/",22,[],[{"e":4088}],[{"v":4088}],[{"c":4089}],[{"cc":4090}],{}],[1,"maariv.co.il",2,"^https?://(www\\.)?maariv\\.co\\.il/",22,[4091],[{"e":4092}],[{"v":4092}],[{"c":4092},{"timeout":4000,"optional":true,"w":2387},{"if":{"e":2387},"then":[{"if":{"e":1250},"then":[{"k":1250}]},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[{"cc":4093}],{}],[1,"mackeeper",0,"^https?://(\\w+\\.)?mackeeper\\.com/",22,[4094],[{"e":4095}],[{"v":4095}],[{"c":4096}],[{"cc":4097}],{}],[1,"mainichi",2,"^https?://(\\w+\\.)?mainichi\\.jp/",22,[],[{"e":4098},{"negated":true,"e":1248}],[{"v":4098}],[{"c":4099}],[{"check":"none","timeout":2000,"wv":4100}],{}],[1,"mainlinemenswear",2,"^https://(www\\.)?mainlinemenswear\\.co\\.uk/",22,[4101],[{"e":4102}],[{"v":4102}],[{"c":4103},{"wv":4104},{"all":true,"optional":true,"k":4105},{"c":4106}],[],{}],[1,"makitatools",2,"^https://(www\\.)?makitatools\\.com/",22,[4107],[{"e":4107}],[{"v":4107}],[{"c":4108},{"c":4109},{"check":"none","wv":4107}],[{"check":"none","v":4107}],{}],[1,"malaysiaairlines.com",0,"^https?://(\\w+\\.)?malaysiaairlines\\.com/",22,[],[{"e":4110}],[{"v":4110}],[{"c":4111},{"wv":4112},{"all":true,"optional":true,"k":4113},{"c":4114}],[],{}],[1,"mango",2,"^https://(shop\\.mango|www\\.mangooutlet)\\.com/",22,[4115],[{"e":4116}],[{"v":4116}],[{"if":{"e":4117},"then":[{"retry":5,"retryInterval":500,"c":4117}],"else":[{"retry":5,"retryInterval":500,"c":4118},{"retry":5,"retryInterval":500,"c":4119}]}],[{"cc":4120}],{}],[1,"maree-info",2,"^https?://(www\\.)?maree\\.info/",22,[4121],[{"e":4122}],[{"v":4122}],[{"c":4123},{"check":"none","timeout":3000,"optional":true,"wv":4122}],[{"cc":4124}],{}],[1,"massaggiamilano",2,"^https?://(www\\.)?massagg(iamilano|iemozionali)\\.it/",22,[4125],[{"e":4126}],[{"v":4126}],[{"c":4126},{"c":4127}],[{"check":"none","timeout":5000,"wv":4128}],{}],[1,"massgeneralbrigham",0,"^https?://(\\w+\\.)?massgeneralbrigham\\.org/",22,[4129],[{"e":4130}],[{"v":4130}],[{"c":4130}],[{"negated":true,"e":4129}],{}],[1,"matemaks",1,"^https?://(www\\.)?matemaks\\.pl/",22,[4131],[{"e":4132}],[{"v":4131}],[{"h":4131}],[],{}],[1,"maticrobots-com",2,"^https?://(\\w+\\.)?maticrobots\\.com/",22,[4133],[{"e":4133}],[{"v":4133}],[{"c":4134},{"wv":4135},{"c":4136},{"c":4137}],[],{}],[1,"matspar-se",2,"^https?://(www\\.)?matspar\\.se/",22,[4138],[{"e":4139}],[{"v":4139}],[{"c":4140},{"w":4141},{"if":{"e":4142},"then":[{"k":4141}]},{"k":4143}],[{"check":"none","timeout":5000,"wv":4139}],{}],[1,"mblock",1,"^https?://ide\\.mblock\\.cc/",22,[4144],[{"e":4145}],[{"v":4144}],[{"h":4144}],[],{}],[1,"medium",1,"^https://([a-z0-9-]+\\.)?medium\\.com/",10,[],[{"e":4146}],[{"v":4146}],[{"h":4146}],[],{}],[1,"meduza",0,"^https?://(\\w+\\.)?meduza\\.io/",10,[4147],[{"e":4148}],[{"v":4148}],[{"c":4148}],[{"check":"none","timeout":2000,"wv":4147}],{}],[1,"mega.io",2,"^https?://(\\w+\\.)?mega\\.(io|nz)/",22,[4149],[{"e":4150}],[{"v":4149}],[{"if":{"v":4151},"then":[{"k":4151}],"else":[{"k":4150},{"wv":4152},{"all":true,"optional":true,"k":4153},{"k":4152}]}],[{"cc":3690}],{}],[1,"menti.com",2,"^https?://(www\\.)?menti\\.com/",22,[4154],[{"e":4155}],[{"v":4155}],[{"retry":10,"retryInterval":500,"c":4156}],[{"cc":4157}],{}],[1,"meowdb.com",2,"^https?://(\\w+\\.)?meowdb\\.com/",22,[4158,663],[{"e":4159}],[{"v":4158}],[{"c":4159},{"timeout":3000,"optional":true,"w":664},{"if":{"e":664},"then":[{"wait":500},{"eval":"EVAL_CONSENTMANAGER_NCMP_REJECT"}]}],[{"cc":4160}],{}],[1,"merito.pl",2,"^https?://(\\w+\\.)?merito\\.pl/",22,[],[{"e":4161}],[{"v":4162}],[{"c":4163},{"wv":4164},{"all":true,"optional":true,"k":4165},{"k":4166}],[{"cc":3536}],{}],[1,"meta-cookie-dialog-v2",2,"^https?://(\\w+\\.)?meta\\.com/",22,[],[{"e":4167}],[{"v":4167}],[{"retry":20,"retryInterval":500,"c":4167},{"check":"none","wv":4167}],[],{}],[1,"meteocat",2,"^https?://(\\w+\\.)?meteo\\.cat/",22,[4168],[{"e":4169}],[{"v":4168}],[{"c":4169}],[{"cc":4170}],{}],[1,"midasbuy",2,"^https://(www\\.)?midasbuy\\.com/",22,[4171],[{"e":4172}],[{"v":4172}],[{"c":4172}],[{"cc":4173},{"cc":4174}],{}],[1,"midway-usa",1,"^https://www\\.midwayusa\\.com/",22,[4175],[{"e":4175}],[{"v":4175}],[{"h":4175}],[],{}],[1,"miles-and-more",2,"^https://(www\\.)?miles-and-more\\.com/",22,[4176],[{"e":4177}],[{"v":4178}],[{"wait":500},{"c":4178}],[{"cc":4179}],{}],[1,"mipro.com.tw",2,"^https?://(\\w+\\.)?mipro\\.com\\.tw/",22,[4180],[{"e":4181}],[{"v":4182}],[{"c":4182}],[{"negated":true,"e":4180}],{}],[1,"misli",2,"^https?://(www\\.)?misli\\.az/",22,[],[{"e":4183}],[{"v":4184}],[{"c":4185}],[{"check":"none","timeout":2000,"wv":4184}],{}],[1,"mitelcel",1,"^https?://(www\\.)?mitelcel\\.com/",22,[988,4186],[{"e":4187}],[{"v":988}],[{"h":4188}],[{"check":"none","v":988}],{}],[1,"mites.gob.es",2,"^https?://(\\w+\\.)?mites\\.gob\\.es/",22,[4189,3493],[{"e":4190}],[{"v":4190}],[{"c":4190},{"wv":4191},{"all":true,"optional":true,"k":4192},{"k":4191}],[{"cc":4193},{"negated":true,"cc":4194}],{}],[1,"mitrejsevejr.dk",2,"^https?://(www\\.)?mitrejsevejr\\.dk/",22,[4195],[{"e":4196}],[{"v":680}],[{"c":4196}],[{"cc":4197}],{}],[1,"mizuno.com",2,"^https?://(\\w+\\.)?mizuno\\.com/",22,[118],[{"e":4198}],[{"v":118}],[{"c":4198}],[{"cc":4199}],{}],[1,"mobile.de",2,"^https?://([a-z0-9-]+\\.)?mobile\\.de/",22,[4200],[{"e":4200}],[{"v":4201}],[{"retry":3,"retryInterval":500,"c":4202}],[{"wait":500},{"cc":4203}],{}],[1,"modelsociety",2,"^https?://(www\\.)?modelsociety\\.com/",22,[4204],[{"e":4204}],[{"v":4204}],[{"c":4205},{"timeout":3000,"optional":true,"c":4206}],[{"check":"none","timeout":2000,"wv":4204}],{}],[1,"monex-co-jp",2,"^https?://(\\w+\\.)?monex\\.co\\.jp/",22,[4207],[{"e":4208}],[{"v":4207}],[{"c":4208}],[{"check":"none","v":4207}],{}],[1,"money.co.uk",2,"^https?://(www\\.)?money\\.co\\.uk/",10,[4209],[{"e":4210}],[{"v":4210}],[{"all":true,"optional":true,"k":4211},{"c":4210}],[{"cc":3690}],{}],[1,"moneybird",2,"^https?://(\\w+\\.)?moneybird\\.(nl|com|de|be)/",22,[],[{"exists":["mb-cookie-modal-component","#mb-cookie-modal"]}],[{"visible":["mb-cookie-modal-component","#mb-cookie-modal[open]"]}],[{"waitForThenClick":["mb-cookie-modal-component","#show-preferences"]},{"waitForVisible":["mb-cookie-modal-component","#preferences-view"]},{"if":{"exists":["mb-cookie-modal-component","#check-analytical:checked"]},"then":[{"click":["mb-cookie-modal-component","#check-analytical"]}]},{"if":{"exists":["mb-cookie-modal-component","#check-thirdparty:checked"]},"then":[{"click":["mb-cookie-modal-component","#check-thirdparty"]}]},{"waitForThenClick":["mb-cookie-modal-component","#save-preferences"]}],[{"cc":4212},{"cc":4213}],{}],[1,"morgenlevering.no",0,"^https?://(www\\.)?morgenlevering\\.no/",22,[4214],[{"e":4215}],[{"v":4215}],[{"c":4216},{"timeout":2000,"wv":4217},{"all":true,"optional":true,"k":4218},{"c":4219}],[{"cc":4220}],{}],[1,"mos-cudzoziemcy-gov-pl",1,"^https?://mos\\.cudzoziemcy\\.gov\\.pl/",22,[4221],[{"e":4222}],[{"v":4222}],[{"h":4221}],[],{}],[1,"mq.edu.au",2,"^https?://(\\w+\\.)?mq\\.edu\\.au/",10,[4223],[{"exists":["mq-alert-cookies",".alert"]}],[{"visible":["mq-alert-cookies",".alert"],"check":"any"}],[{"if":{"exists":["mq-alert-cookies[variant=tiktok]",".alert .button.secondary"]},"then":[{"waitForThenClick":["mq-alert-cookies[variant=tiktok]",".alert .button.secondary"]}],"else":[{"waitForThenClick":["mq-alert-cookies[variant=cookies]",".alert .button-container button"]}]}],[{"waitForVisible":["mq-alert-cookies",".alert"],"check":"none","timeout":2000}],{}],[1,"mrchadd",2,"^https?://(www\\.)?mrchadd\\.nl/",22,[],[{"e":4224}],[{"v":4224}],[{"c":4225},{"wv":4226},{"all":true,"optional":true,"k":4227},{"c":4228}],[{"check":"none","v":4224}],{}],[1,"msn",0,"^https?://(www\\.)?msn\\.com/",10,[4229,4230],[{"e":4229}],[{"v":4229}],[{"c":4231}],[{"cc":2538}],{}],[1,"multicalcolo",2,"^https?://(www\\.)?multicalcolo\\.it/",22,[4232],[{"e":4233}],[{"v":4233}],[{"k":4234},{"check":"none","wv":4232}],[{"cc":4235}],{}],[1,"myhora.com",2,"^https?://(\\w+\\.)?myhora\\.com/",22,[],[{"v":4236},{"check":"none","v":1249}],[{"v":4236}],[{"c":4236}],[{"check":"none","timeout":2000,"wv":4237}],{}],[1,"myjobquote",2,"^https?://(www\\.)?myjobquote\\.co\\.uk/",22,[4238],[{"e":4239}],[{"v":4239}],[{"c":4240},{"wv":4241},{"all":true,"optional":true,"k":4242},{"k":4241}],[],{}],[1,"mypharmacy.co.uk",2,"^https?://(www\\.)?mypharmacy\\.co\\.uk/",22,[],[{"e":4243}],[{"v":4244}],[{"c":4245},{"c":4246}],[{"cc":4247}],{}],[1,"nba.com",1,"^https://(www\\.)?nba\\.com/",22,[4248],[{"e":4248}],[{"v":4248}],[{"h":4248}],[],{}],[1,"ndl-go-jp",2,"^https://([a-z0-9-]+\\.)?ndl\\.go\\.jp/",22,[4249],[{"e":4250}],[{"v":4250}],[{"c":4251}],[{"timeout":2000,"check":"none","wv":4250}],{}],[1,"nederlandseloterij",2,"^https?://([a-z0-9-]+\\.)?nederlandseloterij\\.nl/",22,[4252,4253],[{"e":4254}],[{"v":4254}],[{"c":4255}],[{"timeout":2000,"check":"none","wv":4256}],{}],[1,"nelf-gov-ng",2,"^https://(\\w+\\.)?nelf\\.gov\\.ng/",22,[4257],[{"e":4258}],[{"v":4258}],[{"c":4258},{"wv":4259},{"c":4260}],[{"cc":4261}],{}],[1,"nestpensions",0,"^https?://(www\\.)?nestpensions\\.org\\.uk/",22,[4262],[{"e":4263}],[{"v":4262}],[{"c":4263}],[{"cc":4264}],{}],[1,"netbeat.de",2,"^https://(www\\.)?netbeat\\.de/",22,[4265],[{"e":4265}],[{"v":4265}],[{"c":4266}],[],{}],[1,"newsbreak",0,"^https?://(www\\.)?newsbreak\\.com/",10,[],[{"e":4267}],[{"v":4267}],[{"c":4267}],[{"check":"none","timeout":2000,"wv":4267}],{}],[1,"newyorker-de",2,"^https?://(www\\.)?newyorker\\.de/",22,[],[{"e":4268}],[{"visible":["cookie-banner",".cookie-banner .cookie-banner-controls"]}],[{"waitForThenClick":["cookie-banner",".cookie-banner-controls > button:nth-child(2)"]}],[{"waitForVisible":["cookie-banner",".cookie-banner"],"timeout":1000,"check":"none"}],{}],[1,"nhm.ac.uk",1,"^https?://(\\w+\\.)?nhm\\.ac\\.uk/",22,[4269,4270],[{"e":4269}],[{"v":4269}],[{"h":4271}],[],{}],[1,"nhnieuws",2,"^https://(www\\.)?nhnieuws\\.nl/",22,[4272],[{"e":4273}],[{"check":"any","v":4273}],[{"c":4274}],[{"eval":"EVAL_NHNIEUWS_TEST"}],{}],[1,"nhs-jobs",2,"^https?://(\\w+\\.)?jobs\\.nhs\\.uk/",22,[50],[{"e":4275}],[{"v":4275}],[{"c":4275}],[],{}],[1,"nhsapp",2,"^https?://(\\w+\\.)?nhsapp\\.service\\.nhs\\.uk/",22,[4276],[{"e":4277}],[{"v":4278}],[{"c":4277}],[{"timeout":1000,"check":"none","wv":4278}],{}],[1,"niedziela-pl",1,"^https?://([\\w-]+\\.)?niedziela\\.pl/",22,[4279],[{"e":4280}],[{"v":4280}],[{"h":4279}],[{"check":"none","v":4280}],{}],[1,"nocturnhq",2,"^https?://(www\\.)?nocturnhq\\.com/",22,[],[{"e":4281}],[{"v":4282}],[{"c":4282}],[{"check":"none","timeout":2000,"wv":4281}],{}],[1,"noord-holland.nl",2,"^https?://(\\w+\\.)?noord-holland\\.nl/",22,[975],[{"e":4283}],[{"v":975}],[{"if":{"e":4284},"then":[{"all":true,"optional":true,"k":4285},{"c":4286}],"else":[{"c":4287}]}],[],{}],[1,"nordea",2,"^https?://([a-z0-9-]+\\.)?nordea\\.(se|fi|no|dk)/",22,[],[{"e":4288}],[{"v":855}],[{"all":true,"optional":true,"k":4289},{"c":4290}],[{"cc":4291}],{}],[1,"nordnet",2,"^https?://(www\\.)?nordnet\\.(dk|se|no|fi)/",22,[],[{"e":4292}],[{"v":4292}],[{"c":4293}],[{"cc":4294}],{}],[1,"northwell.edu",1,"^https?://(\\w+\\.)?northwell\\.edu/",22,[4295],[{"exists":["nwhlit-gdpr-banner",".nwhlit-gdpr-banner"]}],[{"visible":["nwhlit-gdpr-banner",".nwhlit-gdpr-banner"]}],[{"h":4295}],[],{}],[1,"nos.nl",1,"^https://nos\\.nl/",22,[1823],[{"e":1823}],[{"visible":["ccm-notification"]}],[{"h":1823}],[],{}],[1,"noticiasdatv",1,"^https?://(\\w+\\.)?noticiasdatv\\.uol\\.com\\.br/",22,[4296],[{"e":4297}],[{"v":4296},{"negated":true,"cc":3445}],[{"h":4296}],[],{}],[1,"nperf",2,"^https?://(\\w+\\.)?nperf\\.com/",22,[],[{"e":4298}],[{"v":4298}],[{"c":4298}],[{"cc":4299}],{}],[1,"nts-org-uk",2,"^https?://(\\w+\\.)?nts\\.org\\.uk/",22,[4300],[{"e":4301}],[{"v":4302}],[{"c":4303},{"timeout":2000,"wv":4301},{"if":{"e":4304},"then":[{"all":true,"k":4304}]},{"k":4301}],[{"cc":4305}],{}],[1,"ntvspor.net",2,"^https?://(\\w+\\.)?ntvspor\\.net/",22,[4306],[{"v":4307}],[{"v":4307}],[{"c":4307},{"timeout":5000,"optional":true,"w":2387},{"if":{"e":2387},"then":[{"if":{"e":1250},"then":[{"k":1250}],"else":[{"e":1251}]},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[{"cc":4308}],{}],[1,"nutri.se",0,"^https?://(www\\.)?nutri\\.se/",22,[4309],[{"e":4310}],[{"v":4310}],[{"c":4311},{"c":4312}],[{"cc":4313},{"cc":656}],{}],[1,"octoparse",2,"^https?://(\\w+\\.)?octoparse\\.(com|jp|de|fr|es|ai)/",22,[4314],[{"e":4315}],[{"v":4315}],[{"c":4315},{"check":"none","timeout":2000,"wv":4314}],[],{}],[1,"octopusenergy-it",2,"^https?://(www\\.)?octopusenergy\\.it/",22,[],[{"e":4316}],[{"v":4316}],[{"c":4316},{"w":4317},{"if":{"e":4318},"then":[{"k":4317}]},{"if":{"e":4319},"then":[{"k":4320}]},{"c":4321}],[{"cc":4322}],{}],[1,"oechsle",2,"^https?://(www\\.)?oechsle\\.pe/",22,[50,4323],[{"e":4324}],[{"v":50}],[{"c":4324},{"c":4325}],[{"cc":4005}],{}],[1,"ofsted-reports-cosmetic",1,"^https?://reports\\.ofsted\\.gov\\.uk/",22,[4326],[{"e":4327}],[{"v":4327}],[{"h":4326}],[{"check":"none","v":4327}],{}],[1,"ok",0,"^https://(\\w+\\.)?ok\\.ru/",22,[4328],[{"e":4329}],[{"v":4329}],[{"retry":6,"retryInterval":1000,"c":4330},{"wv":4331},{"wait":500},{"all":true,"optional":true,"k":4332},{"c":4333}],[],{}],[1,"okayama-kanko-jp",2,"^https?://(www\\.)?okayama-kanko\\.jp/",22,[2998],[{"e":4334}],[{"v":2998}],[{"c":4334},{"check":"none","wv":2998}],[],{}],[1,"oko-press",2,"^https?://(www\\.)?oko\\.press/",22,[4335],[{"e":4336}],[{"v":4335}],[{"c":4337},{"wv":4338},{"if":{"e":4339},"then":[{"k":4338}]},{"c":4340}],[{"check":"none","timeout":2000,"wv":4335},{"cc":4341}],{}],[1,"olvg",2,"^https?://(www\\.)?olvg\\.nl/",22,[4342],[{"e":4343}],[{"v":4344}],[{"c":4343},{"c":4345},{"check":"none","timeout":2000,"optional":true,"wv":4342}],[{"cc":4346}],{}],[1,"ometv.pl",2,"^https?://(\\w+\\.)?ometv\\.pl/",22,[],[{"e":4347}],[{"v":4348}],[{"c":4347}],[{"check":"none","v":4348}],{}],[1,"omroepflevoland",2,"^https?://(www\\.)?omroepflevoland\\.nl/",22,[],[{"e":4349}],[{"check":"any","v":4349}],[{"if":{"v":4350},"then":[{"k":4351},{"k":4352},{"if":{"v":4353},"then":[{"k":4353}]}]},{"if":{"v":4354},"then":[{"k":4355}]}],[{"check":"none","timeout":2000,"wv":4349}],{}],[1,"onecall-no",0,"^https?://(www\\.)?onecall\\.no/",22,[4356],[{"e":4357}],[{"v":4356}],[{"if":{"e":4358},"then":[{"k":4357}]},{"c":4359}],[{"cc":4360}],{}],[1,"onlineradiobox",1,"^https?://(\\w+\\.)?onlineradiobox\\.com/",22,[4361],[{"e":4362}],[{"v":4361}],[{"h":4361}],[{"check":"none","v":4361}],{}],[1,"onlyFans.com",2,"^https://onlyfans\\.com/",22,[4363],[{"e":4363}],[{"e":4363}],[{"k":4364},{"if":{"e":4365},"then":[{"all":true,"k":4366},{"k":4367}]}],[],{}],[1,"opalcollection-com",1,"^https://(www\\.)?opalcollection\\.com/",22,[4368],[{"v":4369}],[{"v":4368}],[{"h":4368}],[],{}],[1,"openai",0,"^https://([a-z0-9-]+\\.)?openai\\.com/",22,[4370],[{"e":4370}],[{"v":4370}],[{"c":4371}],[{"wait":500},{"cc":4372}],{}],[1,"opera.com",0,"^https?://(www\\.|)?opera\\.com/",22,[612],[{"e":4373}],[{"v":4373}],[{"all":true,"timeout":500,"optional":true,"c":4374},{"c":4375}],[{"cc":4376},{"negated":true,"cc":4377}],{}],[1,"optum",2,"^https?://(\\w+\\.)?optum\\.com/",22,[4378],[{"e":4379}],[{"v":4379}],[{"c":4379}],[{"check":"none","timeout":2000,"wv":4378}],{}],[1,"optyczne-pl",1,"^https?://(\\w+\\.)?optyczne\\.pl/",22,[4380],[{"e":4381}],[{"v":4380}],[{"h":4380}],[],{}],[1,"orbys",1,"^https?://(\\w+\\.)?orbys\\.eu/",22,[4382],[{"e":4383}],[{"v":4382}],[{"h":4382}],[{"check":"none","v":4382}],{}],[1,"oresundstag",2,"^https?://(www\\.)?oresundstag\\.se/",22,[4384],[{"e":4385}],[{"v":4386}],[{"all":true,"optional":true,"k":4387},{"c":4388}],[{"cc":2547}],{}],[1,"osf.io",1,"^https?://(\\w+\\.)?osf\\.io/",22,[4389],[{"e":4390}],[{"v":4390}],[{"h":4389}],[],{}],[1,"oslosportslager.no",0,"^https?://(www\\.)?oslosportslager\\.no/",22,[4391],[{"e":4392}],[{"v":4391}],[{"c":4392}],[{"cc":4393}],{}],[1,"ourworldindata",2,"^https://ourworldindata\\.org/",22,[4394],[{"e":4394}],[{"v":4395}],[{"c":4396}],[],{}],[1,"pabcogypsum",2,"^https?://(www\\.)?pabcogypsum\\.com/",22,[4397],[{"e":4398}],[{"v":4398}],[{"wv":4399},{"all":true,"optional":true,"k":4400},{"c":4399}],[{"cc":4401},{"cc":4402},{"cc":4403}],{}],[1,"pakamera.pl",2,"^https?://(\\w+\\.)?pakamera\\.pl/",22,[4404],[{"e":4404}],[{"v":4405}],[{"c":4406},{"wv":4407},{"all":true,"optional":true,"k":4408},{"k":4407}],[{"check":"none","wv":4405}],{}],[1,"palace-company",1,"^https://(www\\.)?(moonpalace|palaceresorts|leblancsparesorts|baglionihotels)\\.com/",22,[612,4409],[{"e":4410}],[{"v":4410}],[{"h":4411}],[],{}],[1,"pantip",1,"^https?://(\\w+\\.)?pantip\\.com/",22,[4412],[{"e":4413}],[{"v":4412}],[{"h":4412}],[{"check":"none","v":4412}],{}],[1,"paychex",1,"^https://(www\\.)?paychex\\.com/",22,[4414],[{"e":4414}],[{"v":4414}],[{"h":4414}],[],{}],[1,"payfip",1,"^https?://(www\\.)?payfip\\.gouv\\.fr/",22,[4415],[{"e":4416}],[{"check":"any","v":4415}],[{"h":4415}],[{"check":"none","v":4415}],{}],[1,"pcloud",2,"^https?://(\\w+\\.)?pcloud\\.com/",22,[],[{"e":4417}],[{"v":4417}],[{"c":4418},{"wv":4419},{"all":true,"optional":true,"k":4420},{"k":4421}],[{"cc":4422}],{}],[1,"pcspecialist",2,"^https?://(www\\.)?pcspecialist\\.[a-z.]+/",22,[4423,4424],[{"e":4425}],[{"v":4424}],[{"c":4425}],[{"cc":4426}],{}],[1,"pekao24",2,"^https?://(www\\.)?pekao24\\.pl/",22,[4427],[{"e":4428}],[{"v":4428}],[{"c":4429}],[{"cc":4430}],{}],[1,"pensionsmyndigheten",2,"^https?://(\\w+\\.)?pensionsmyndigheten\\.se/",22,[4431],[{"e":4431}],[{"v":4431}],[{"c":4432}],[{"cc":4433}],{}],[1,"peppes.no",2,"^https?://(\\w+\\.)?peppes\\.no/",22,[4434],[{"e":4435}],[{"v":4435}],[{"all":true,"optional":true,"k":4436},{"c":4435},{"check":"none","timeout":2000,"wv":4434}],[],{}],[1,"pfron-gov-pl",2,"^https?://(www\\.)?pfron\\.(gov|org)\\.pl/",22,[3781],[{"e":4437}],[{"v":4437}],[{"retry":3,"retryInterval":500,"c":4437}],[{"cc":4438}],{}],[1,"pharmasave",2,"^https?://(www\\.)?pharmasave\\.com/",22,[1388],[{"e":4439}],[{"v":4439}],[{"retry":10,"retryInterval":500,"c":4440},{"check":"none","wv":1388}],[{"cc":4441}],{}],[1,"pinterest-business",2,"^https://[a-z]*\\.pinterest\\.com/",22,[4442],[{"e":4442}],[{"v":4443}],[{"c":4444}],[],{}],[1,"pitt-edu",1,"^https?://(\\w+\\.)?pitt\\.edu/",22,[4445],[{"e":4445}],[{"v":4445}],[{"h":4445}],[],{}],[1,"pizzapilgrims.co.uk",2,"^https?://(www\\.)?pizzapilgrims\\.co\\.uk/",10,[4446],[{"e":4447}],[{"v":4448}],[{"c":4449},{"wv":4450},{"all":true,"optional":true,"k":4451},{"k":4452}],[{"cc":4453},{"cc":4454}],{}],[1,"planteportalen.no",2,"^https?://(www\\.)?planteportalen\\.no/",22,[],[{"e":4455}],[{"v":4456}],[{"c":4457}],[{"cc":4458}],{}],[1,"plazavea",2,"^https?://(www\\.)?plazavea\\.com\\.pe/",22,[4459],[{"e":4460}],[{"v":4460}],[{"c":4461},{"c":4462}],[{"check":"none","timeout":1000,"wv":4459}],{}],[1,"plex.tv",2,"^https?://(\\w+\\.)?plex\\.tv/",22,[4463,4464,4465],[{"any":[{"e":4463},{"e":4466},{"e":4464},{"e":4465}]}],[{"any":[{"v":4463},{"v":4466},{"v":4464},{"v":4465}]}],[{"if":{"v":4466},"then":[{"c":4467},{"timeout":5000,"optional":true,"c":4468}],"else":[{"if":{"v":4465},"then":[{"c":4469}],"else":[{"c":4470}]}]}],[{"cc":4471}],{}],[1,"plos",0,"^https://([.a-zA-Z0-9-]+\\.)?plos\\.org/",22,[612],[{"e":4472}],[{"v":4472}],[{"all":true,"optional":true,"k":4473},{"waitForThenClick":["#cookie-consent","xpath///button[contains(., 'Save Selected')]"]}],[{"cc":4474}],{}],[1,"pnb-bank",1,"^https://([a-z0-9-]+\\.)?(pnb\\.bank\\.in|pcppnb\\.com)/",22,[4475],[{"e":4476}],[{"v":4475}],[{"h":4475}],[],{}],[1,"podimo",2,"^https?://(www\\.)?podimo\\.com/",22,[],[{"e":4477}],[{"check":"any","v":4477}],[{"if":{"v":4478},"then":[{"c":4478}],"else":[{"c":4479}]},{"wv":4480},{"all":true,"optional":true,"k":4481},{"c":4482}],[{"cc":4483},{"negated":true,"cc":4484}],{}],[1,"poki",2,"^https?://(\\w+\\.)?poki\\.com/",22,[4485],[{"e":4486}],[{"v":4486}],[{"c":4486}],[{"check":"none","timeout":2000,"wv":4487}],{}],[1,"pornhub-compact-cookie-banner",0,"^https://(\\w+\\.)?pornhub\\.(com|org)/",22,[4488],[{"e":4489}],[{"v":4489}],[{"k":4489}],[],{}],[1,"pornhub.com",0,"^https://(\\w+\\.)?pornhub\\.(com|org)/",22,[4490],[{"e":4491}],[{"v":4491}],[{"if":{"e":4492},"then":[{"c":4492}]},{"if":{"e":4493},"then":[{"k":4493}],"else":[{"c":4494}]}],[],{}],[1,"pornpics.de",2,"^https?://(www\\.)?pornpics\\.(com|de)/",22,[],[{"e":4495}],[{"v":4495}],[{"c":4496}],[{"cc":4497}],{}],[1,"posthog",2,"^https?://(www\\.)?posthog\\.com/",22,[],[{"e":4498}],[{"v":4498}],[{"c":4499}],[{"check":"none","timeout":2000,"wv":4498}],{}],[1,"posthog.com",2,"^https?://(www\\.)?posthog\\.com/",22,[],[{"e":4500}],[{"v":4500}],[{"c":4501},{"check":"none","wv":4500}],[{"eval":"EVAL_POSTHOG_TEST"}],{}],[2,"postnl",0,"^https://([a-z]*\\.)?postnl\\.nl/",22,[4502],[{"e":4502}],[{"visible":["pnl-cookie-wall-widget",".pnl-cookie-wall"]}],[{"waitForThenClick":["pnl-cookie-wall-widget",".cookie-overview__footer button.stamp-button--variant-secondary:last-child"]},{"waitForVisible":["pnl-cookie-wall-widget",".pnl-cookie-wall"],"check":"none","timeout":3000,"optional":true},{"setStyle":"","selector":"body","optional":true}],[{"cc":4503}],{}],[1,"povr",0,"^https://povr\\.com/",22,[],[{"e":4504}],[{"v":4504}],[{"h":4505},{"if":{"e":4506},"then":[{"w":4507},{"all":true,"optional":true,"k":4508},{"c":4509},{"eval":"EVAL_POVR_GOBACK"}],"else":[{"c":4510}]}],[],{}],[1,"praca-pl",2,"^https?://(www\\.)?praca\\.pl/",22,[4511],[{"e":4512}],[{"v":4512}],[{"c":4512},{"wv":4513},{"k":4512}],[{"check":"none","wv":4514}],{}],[1,"praktikertjanst",2,"^https?://(www\\.)?praktikertjanst\\.se/",22,[4515],[{"e":4516}],[{"v":4517}],[{"all":true,"optional":true,"k":4518},{"c":4517}],[{"cc":4519}],{}],[1,"privateproperty",0,"^https?://(www\\.)?privateproperty\\.co\\.za/",22,[4520],[{"e":4521}],[{"v":4521}],[{"c":4522},{"c":4523}],[{"check":"none","timeout":2000,"wv":4521},{"check":"none","v":4524}],{}],[1,"professoren-tum-de",2,"^https?://(www\\.)?professoren\\.tum\\.de/",22,[3206],[{"e":4525}],[{"v":4525}],[{"c":4526}],[{"cc":1641}],{}],[1,"profiler-dk",1,"^https?://(www\\.)?(profiler|debtor)\\.dk/",22,[4527],[{"e":4528}],[{"v":4527}],[{"h":4527}],[],{}],[1,"properstar",2,"^https?://((www\\.)?properstar\\.[a-z.]+|international\\.immobiliare\\.it)/",22,[4529],[{"e":4530}],[{"v":4531}],[{"timeout":15000,"w":4532},{"c":4530},{"timeout":3000,"wv":4533},{"all":true,"optional":true,"k":4534},{"retry":2,"c":4535}],[{"check":"none","timeout":2000,"wv":4531}],{}],[1,"publicmobile",2,"^https?://(www\\.)?publicmobile\\.ca/",22,[4536],[{"e":4536}],[{"v":4537}],[{"c":4538},{"wv":4539},{"all":true,"optional":true,"k":4540},{"c":4541},{"check":"none","timeout":3000,"wv":4537}],[{"cc":4542}],{}],[1,"puesc-gov-pl",2,"^https?://(www\\.)?puesc\\.gov\\.pl/",22,[4543],[{"e":4544}],[{"v":4544}],[{"retry":3,"retryInterval":500,"c":4544}],[{"cc":4545}],{}],[1,"qudosbank-com-au",2,"^https?://(www\\.)?qudosbank\\.com\\.au/",22,[4546],[{"e":4547}],[{"v":4546}],[{"c":4547},{"check":"none","timeout":2000,"wv":4546}],[],{}],[3,"racv",1,"^https?://(www\\.)?racv\\.com\\.au/",10,[4548],[{"e":4549}],[{"v":4549}],[{"h":4548},{"stylesheet":"body.gdpr-active { overflow: auto !important; } body.gdpr-active::before { display: none !important; }","stylesheetId":"racv-gdpr-backdrop"}],[],{}],[1,"random-org",2,"^https?://(\\w+\\.)?random\\.org/",22,[50],[{"e":4550}],[{"v":50}],[{"if":{"e":4551},"then":[{"k":4552}]},{"if":{"e":4553},"then":[{"k":4554}]},{"c":4555}],[{"cc":4556}],{}],[1,"raspberrypi.com",0,"^https://([a-z0-9-]+\\.)?raspberrypi\\.com/",10,[],[{"e":4557}],[{"v":4557}],[{"c":4557}],[{"check":"none","v":4557}],{}],[1,"readawrite",2,"^https?://(www\\.)?readawrite\\.com/",22,[],[{"e":4558}],[{"v":4559}],[{"k":4560}],[{"check":"none","v":4559}],{}],[1,"readly",2,"^https://([a-z0-9-]+\\.)?readly\\.(com|co)/",22,[4561,4562],[{"e":4563}],[{"check":"any","v":4563}],[{"if":{"e":4564},"then":[{"c":4564}],"else":[{"c":4565},{"if":{"e":4566},"then":[{"all":true,"c":4566}],"else":[]},{"c":4567}]}],[],{}],[1,"realme",2,"^https?://(\\w+\\.)?realme\\.com/",22,[4568,4569],[{"e":4570}],[{"v":4571}],[{"if":{"e":4572},"then":[{"c":4573}],"else":[{"c":4574}]}],[],{}],[1,"reddit.com",2,"^https://(www|old)\\.reddit\\.com/",22,[4575],[{"e":4576}],[{"v":4576}],[{"c":4577}],[{"cc":4578}],{}],[1,"refurbed",2,"^https?://(www\\.)?refurbed\\.(com|co\\.uk|[a-z]{2})/",22,[4579],[{"e":4580}],[{"v":4579}],[{"c":4580},{"check":"none","timeout":2000,"wv":4579}],[{"cc":4581},{"cc":4582}],{}],[1,"regjeringen.no",2,"^https?://(www\\.)?regjeringen\\.no/",22,[4583],[{"e":4584}],[{"v":4585}],[{"c":4586}],[{"check":"none","timeout":2000,"wv":4583}],{}],[1,"rejestr.io",0,"^https?://(www\\.)?rejestr\\.io/",22,[],[{"e":4587}],[{"v":4587}],[{"c":4587}],[{"timeout":1000,"check":"none","wv":4587}],{}],[1,"remarkable.com",1,"^https://(www\\.)?remarkable\\.com/",22,[4588],[{"e":4589}],[{"v":4589}],[{"h":4588}],[],{}],[1,"renaud-bray",2,"^https?://(www\\.)?renaud-bray\\.com/",22,[50],[{"e":4590}],[{"v":50}],[{"c":4591},{"wv":4592},{"c":4593}],[{"check":"none","v":50},{"check":"none","v":4592}],{}],[1,"restaurants.nl",2,"^https?://(\\w+\\.)?restaurants\\.nl/",22,[],[{"e":4594}],[{"v":4594}],[{"c":4595}],[{"check":"none","v":4594}],{}],[1,"reuma.nl",2,"^https?://(www\\.)?reuma\\.nl/",22,[4596],[{"e":4597}],[{"v":4597}],[{"if":{"e":4598},"then":[{"k":4598}]},{"w":4599},{"all":true,"optional":true,"k":4600},{"c":4597}],[{"cc":4601}],{}],[1,"reverb",2,"^https?://(www\\.)?reverb\\.com/",22,[4602],[{"e":4603}],[{"v":4603}],[{"if":{"e":4604},"then":[{"c":4604}],"else":[{"c":4605},{"w":4606},{"all":true,"optional":true,"k":4607},{"c":4608}]}],[{"cc":4609}],{}],[1,"reverb-gdpr-nag",2,"^https?://(www\\.)?reverb\\.com/",22,[],[{"cc":4610},{"e":4611}],[{"v":4612}],[{"retry":5,"retryInterval":500,"c":4611}],[],{}],[1,"reviewsolicitors.co.uk",2,"^https?://(www\\.)?reviewsolicitors\\.co\\.uk/",22,[4613,4614],[{"e":4615}],[{"v":4613}],[{"c":4616},{"wv":4617},{"wait":500},{"k":4617}],[{"cc":4618}],{}],[1,"ria-com",2,"^https?://([\\w-]+\\.)?ria\\.com/",22,[4619],[{"e":4620}],[{"v":4619}],[{"c":4621},{"wv":4622},{"if":{"e":4623},"then":[{"k":4624}]},{"if":{"e":4625},"then":[{"k":4626}]},{"c":4627}],[{"cc":4628}],{}],[1,"rinkabyror-se",1,"^https?://(www\\.)?rinkabyror\\.se/",22,[4629],[{"e":4630}],[{"v":4629}],[{"h":4629}],[],{}],[1,"rittal",2,"^https?://(\\w+\\.)?rittal\\.com/",22,[4079],[{"e":4631}],[{"v":4631}],[{"c":4632}],[{"cc":4633}],{}],[1,"roblox",0,"^https://(www\\.)?roblox\\.com/",10,[],[{"e":4634}],[{"v":4635}],[{"c":4636}],[{"cc":4637}],{}],[1,"roblox-creator-hub",0,"^https://create\\.roblox\\.com/",10,[],[{"e":4638}],[{"v":4639}],[{"c":4639},{"check":"none","timeout":2000,"optional":true,"wv":4639},{"timeout":3000,"optional":true,"c":4639}],[{"cc":4640}],{}],[1,"rog-forum.asus.com",2,"^https://rog-forum\\.asus\\.com/",22,[4641],[{"e":4641}],[{"v":4641}],[{"k":4642},{"c":4643}],[],{}],[1,"roll20",2,"^https://([a-z0-9-]+\\.)?roll20\\.net/",22,[4644],[{"e":4645}],[{"v":4644}],[{"c":4646},{"timeout":2000,"wv":4647},{"if":{"e":4648},"then":[{"k":4649}]},{"k":4650}],[{"cc":4651}],{}],[1,"romeo",2,"^https?://(www\\.)?romeo\\.com/",22,[],[{"e":4652}],[{"v":4652}],[{"c":4653},{"wv":4654},{"if":{"e":4655},"then":[{"k":4654}]},{"k":4656},{"check":"none","wv":4652}],[],{}],[1,"route-inn",2,"^https?://(\\w+\\.)?(route-inn|ark-hotel)\\.co\\.jp/",22,[3340],[{"e":4657}],[{"v":4658}],[{"c":4657}],[{"cc":4659}],{}],[1,"rspb.org.uk",0,"^https://(\\w+\\.)?rspb\\.org\\.uk/",10,[4660],[{"e":4660}],[{"v":4660}],[{"c":4661},{"wv":4662},{"c":4663}],[{"cc":4664}],{}],[1,"rt",1,"^https://(www\\.)?(rt\\.com|rt-english\\.com)/",22,[4665],[{"e":4665}],[{"v":4665}],[{"h":4665}],[],{}],[1,"rug-nl",0,"^https?://(\\w+\\.)?rug\\.nl/",10,[4666],[{"e":4667}],[{"v":4666}],[{"c":4667}],[],{}],[1,"rule34-xxx",2,"^https?://(www\\.)?rule34\\.xxx/",22,[4668],[{"e":4668}],[{"v":4668}],[{"c":4669}],[{"cc":4670}],{}],[1,"rutjes",2,"^https?://(www\\.)?rutjes(paardenboxen\\.nl|pferdeboxen\\.de)/",22,[4579],[{"e":4671}],[{"v":4672}],[{"c":4672}],[{"wait":500},{"cc":4673}],{}],[1,"rwth-moodle",2,"^https?://moodle\\.rwth-aachen\\.de/",22,[1296],[{"e":4674}],[{"v":1296}],[{"c":4674}],[{"cc":4675}],{}],[1,"ryanair",0,"^https://(www\\.)?ryanair\\.com/",10,[4676],[{"e":4676}],[{"v":4676}],[{"c":4677}],[{"cc":4678}],{}],[1,"samsung.com",1,"^https://www\\.samsung\\.com/",22,[4679],[{"e":4679}],[{"v":4679}],[{"h":4679}],[],{}],[1,"san-tatsu.jp",2,"^https?://(\\w+\\.)?san-tatsu\\.jp/",22,[4680],[{"e":4681}],[{"v":4681}],[{"c":4681}],[{"cc":4682}],{}],[1,"sanook",2,"^https?://([a-z0-9-]+\\.)?sanook\\.com/",22,[4683],[{"e":4684}],[{"v":4685}],[{"c":4684},{"wv":4686},{"if":{"e":4687},"then":[{"all":true,"k":4687}]},{"retry":2,"retryInterval":500,"c":4686}],[{"cc":4688},{"cc":4689},{"cc":4690}],{}],[1,"saos-org-pl",1,"^https?://(www\\.)?saos\\.org\\.pl/",22,[4691,3570],[{"e":4692}],[{"v":4691}],[{"h":4693}],[{"check":"none","v":4691}],{}],[1,"saturdaysnyc",2,"^https?://(www\\.)?saturdaysnyc\\.com/",22,[4694],[{"e":4695}],[{"v":4694}],[{"c":4695}],[{"cc":4696}],{}],[1,"scb.se",2,"^https?://(www\\.)?scb\\.se/",22,[4697],[{"e":4698}],[{"v":4697}],[{"waitForThenClick":["#kakrutan scb-button[value='inget']","button"]}],[{"check":"none","v":4697}],{}],[1,"schadefonds",2,"^https?://(www\\.)?schadefonds\\.nl/",22,[3206],[{"e":4699}],[{"v":4699}],[{"timeout":2000,"optional":true,"w":4700},{"c":3208}],[],{}],[1,"schumacher.com",2,"^https?://(www\\.)?schumacher\\.com/",22,[],[{"e":4701}],[{"v":4701}],[{"if":{"e":4702},"then":[{"k":4702}],"else":[{"c":4703},{"c":4704}]}],[{"cc":4705},{"cc":4706},{"cc":4707}],{}],[1,"schuurman-schoenen",2,"^https?://(www\\.)?schuurman-(schoenen|schuhe)\\.(nl|be|de)/",10,[4708],[{"e":4709}],[{"v":4710}],[{"c":4711},{"c":4709}],[{"cc":4712}],{}],[1,"scmp",2,"^https://(www\\.)?scmp\\.com/",22,[4713],[{"any":[{"e":4714},{"e":1248}]}],[{"any":[{"v":4714},{"v":2387}]}],[{"timeout":4000,"optional":true,"wv":2387},{"if":{"v":2387},"then":[{"k":1250},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]},{"timeout":3000,"optional":true,"wv":4714},{"h":4713}],[],{}],[1,"scotland-police-uk",1,"^https?://(www\\.)?scotland\\.police\\.uk/",22,[4715],[{"e":4716}],[{"v":4716}],[{"h":4715}],[{"check":"none","v":4715}],{}],[1,"sda-it",2,"^https?://(\\w+\\.)?sda\\.it/",22,[4717],[{"e":4718}],[{"v":4718}],[{"c":4718}],[{"cc":4719},{"negated":true,"cc":4720}],{}],[1,"seg-social",2,"^https?://([a-z0-9-]+\\.)*seg-social\\.(gob\\.)?es/",22,[4721],[{"e":4722}],[{"v":4722}],[{"c":4722}],[{"cc":4723}],{}],[1,"seniorweb",2,"^https?://(www\\.)?seniorweb\\.nl/",22,[4724],[{"e":4724}],[{"v":4724}],[{"c":4725},{"wv":4726},{"k":4726},{"c":4727}],[{"cc":4728}],{}],[1,"seria-group",1,"^https?://(www\\.)?seria-group\\.com/",22,[4729],[{"e":4730}],[{"v":4731}],[{"h":4729}],[{"check":"none","v":4729}],{}],[1,"serpstat-com",1,"^https://(\\w+\\.)?serpstat\\.com/",22,[4732],[{"e":4733}],[{"v":4733}],[{"h":4732}],[],{}],[1,"service2school",2,"^https?://(www\\.)?service2school\\.org/",22,[2282,1413],[{"e":2290},{"negated":true,"cc":4734}],[{"v":2292}],[{"h":2282},{"timeout":5000,"c":1414}],[{"cc":4735}],{}],[1,"sex.com",2,"^https?://(\\w+\\.)?sex\\.com/",22,[4736],[{"e":4737}],[{"v":4738}],[{"w":4739},{"c":4740},{"c":4741}],[{"cc":941}],{}],[1,"sexlog",1,"^https?://([\\w-]+\\.)?sexlog\\.com/",22,[4742],[{"e":4743}],[{"v":4742}],[{"h":4742}],[{"check":"none","v":4742}],{}],[1,"sfanytime",2,"^https?://(www\\.)?sfanytime\\.com/",22,[3578],[{"e":3578}],[{"v":3578}],[{"c":4744},{"wv":4745},{"all":true,"optional":true,"k":4746},{"c":4747}],[{"check":"none","v":3578}],{}],[1,"shein.com",2,"^https?://([a-z]+\\.)?shein\\.com/",22,[4748],[{"e":4749}],[{"v":4749}],[{"c":4749}],[{"timeout":1000,"check":"none","wv":4749}],{}],[1,"shimano-bike",1,"^https?://bike\\.shimano\\.com/",22,[4750],[{"e":4751}],[{"v":4750}],[{"h":4750}],[],{}],[1,"shinden.pl",2,"^https?://(www\\.)?shinden\\.pl/",22,[680],[{"e":4752}],[{"check":"any","v":4752}],[{"h":680},{"timeout":10000,"optional":true,"wv":2499},{"if":{"v":2499},"then":[{"retry":2,"retryInterval":500,"c":2500},{"c":2501},{"check":"none","wv":2499}]}],[],{}],[1,"shoezone",1,"^https?://(www\\.)?shoezone\\.com/",22,[4753],[{"e":4754}],[{"v":4753}],[{"h":4753}],[{"check":"none","v":4753}],{}],[1,"shopquarters",1,"^https?://(www\\.)?shopquarters\\.com/",22,[2160],[{"e":4755}],[{"check":"any","v":4756}],[{"h":4755},{"timeout":2000,"optional":true,"c":2161}],[],{}],[1,"showroomprive",2,"^https?://(\\w+\\.)*(showroomprive\\.\\w+|saldiprivati\\.com)/",22,[4757,4758],[{"e":4759}],[{"v":4760}],[{"c":4759}],[{"cc":4761}],{}],[1,"sian-it",1,"^https?://(www\\.)?sian\\.it/",22,[4762],[{"e":4763}],[{"v":4762}],[{"h":4762}],[{"check":"none","v":4762}],{}],[1,"silver.nu",2,"^https?://(www\\.)?silver\\.nu/",22,[],[{"e":4764}],[{"v":4764}],[{"c":4765},{"timeout":5000,"optional":true,"w":1248},{"if":{"e":1248},"then":[{"if":{"e":1250},"then":[{"k":1250}]},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[{"cc":4766}],{}],[1,"simplehuman-com",2,"^https?://(www\\.)?simplehuman\\.com/",10,[4767],[{"e":4768}],[{"v":4769}],[{"c":4768},{"c":4770}],[],{}],[1,"simyo-nl",2,"^https?://(www\\.)?simyo\\.nl/",10,[4771],[{"v":4771}],[{"v":4771}],[{"c":4772}],[{"cc":4773}],{}],[1,"skatteverket-se",2,"^https?://(www\\.)?skatteverket\\.se/",22,[4774],[{"exists":["skv-cookie-banner",".skv-cookie-banner-root"]}],[{"visible":["skv-cookie-banner",".skv-cookie-banner-root"]}],[{"waitForThenClick":["skv-cookie-banner","#deny-all"]}],[{"cc":4775}],{}],[1,"sl-se",2,"^https?://(www\\.)?sl\\.se/",22,[4776],[{"e":4777}],[{"v":4777}],[{"c":4777}],[{"cc":4778}],{}],[1,"smallpdf",2,"^https?://(www\\.)?smallpdf\\.com/",22,[],[{"e":4779}],[{"v":4779}],[{"c":4780},{"wv":4781},{"all":true,"optional":true,"k":4782},{"k":4781}],[{"cc":4783}],{}],[1,"smartfren",2,"^https?://(www\\.)?smartfren\\.com/",22,[],[{"e":4784}],[{"v":4785}],[{"c":4786}],[{"check":"none","v":4785}],{}],[1,"smile-insurances",2,"^https?://(www\\.)?smile-insurances\\.com/",22,[4787],[{"e":4787}],[{"v":4788}],[{"c":4788}],[{"cc":4789}],{}],[1,"snb.ch",2,"^https?://(www\\.)?snb\\.ch/",22,[4790,4791],[{"e":4792}],[{"v":4793}],[{"c":4792},{"wv":4794},{"all":true,"optional":true,"k":4795},{"k":4794}],[{"check":"none","v":4790}],{}],[1,"solvhealth.com",2,"^https://(www\\.)?solvhealth\\.com/",22,[3547],[{"e":4796}],[{"v":3547}],[{"c":4797},{"check":"none","wv":3547}],[{"check":"none","v":3547}],{}],[1,"spankbang",2,"^https?://(\\w+\\.)?spankbang\\.com/",22,[],[{"e":4798}],[{"v":4798}],[{"c":4799}],[{"timeout":2000,"check":"none","wv":4798}],{}],[1,"speciesplus.net",2,"^https?://(www\\.)?speciesplus\\.net/",22,[4800],[{"e":4801}],[{"v":4800}],[{"c":4802},{"check":"none","wv":4800}],[{"cc":4803}],{}],[1,"spermidinelife-us",1,"^https://(www\\.)?spermidinelife\\.us/",22,[4804],[{"e":4805}],[{"v":4806}],[{"h":4804}],[],{}],[3,"sportmedizin-rheuma",1,"^https?://(www\\.)?sportmedizin-rheuma\\.de/",22,[593],[{"e":595}],[{"v":595}],[{"h":4807},{"stylesheet":"body#home { overflow: visible !important; }"}],[],{}],[1,"sportpesa",1,"^https?://(www\\.)?sportpesa\\.co\\.tz/",22,[4808],[{"e":4809}],[{"v":4808}],[{"h":4808}],[{"check":"none","v":4808}],{}],[1,"sportsmans.com",2,"^https?://(www\\.)?sportsmans\\.com/",22,[4810],[{"e":4810},{"exists":[".dg-consent-banner","button.dg-button.reject_all"]}],[{"check":"any","v":4810}],[{"waitForThenClick":[".dg-consent-banner","button.dg-button.reject_all"]},{"h":4810}],[],{}],[1,"sportstiming",2,"^https?://(www\\.)?sportstiming\\.(dk|se|no|de)/",22,[4811],[{"e":4812}],[{"v":4812}],[{"all":true,"optional":true,"k":4813},{"c":4812}],[{"cc":4814}],{}],[1,"stoneacre.co.uk",2,"^https?://(www\\.)?stoneacre\\.co\\.uk/",22,[],[{"e":4815}],[{"v":4815}],[{"c":4815}],[{"timeout":1000,"check":"none","wv":4815}],{}],[1,"store2000.fr",2,"^https?://(www\\.)?store2000\\.fr/",22,[4816],[{"e":4816}],[{"v":4816}],[{"c":4817},{"h":4816}],[],{}],[1,"strato.de",2,"^https://www\\.strato\\.de/",22,[4818],[{"e":4819}],[{"v":4818}],[{"c":4819},{"wv":4820},{"all":true,"optional":true,"k":4821},{"c":4822}],[{"check":"none","timeout":2000,"wv":4823}],{}],[1,"studentapan",2,"^https?://(www\\.)?studentapan\\.se/",22,[4824],[{"e":4824}],[{"v":4824}],[{"c":4825},{"wv":4826},{"all":true,"optional":true,"k":4827},{"c":4828}],[{"cc":4829}],{}],[2,"stuvia",1,"^https?://(\\w+\\.)?stuvia\\.com/",22,[4830],[{"e":4831}],[{"v":4830}],[{"h":4830},{"addStyle":"display: none !important","selector":"#cookiesPermission"}],[],{}],[1,"sujetdebac.fr",2,"^https?://(www\\.)?sujetdebac\\.fr/",22,[4832],[{"e":4832}],[{"v":4832}],[{"c":4833}],[{"check":"none","v":4832}],{}],[1,"surfshark",2,"^https?://(\\w+\\.)?surfshark\\.com/",22,[4834],[{"e":4834}],[{"v":4834}],[{"if":{"e":4835},"then":[{"k":4835}],"else":[{"k":4836},{"c":4837}]}],[{"cc":4838}],{}],[1,"svt.se",2,"^https://(\\w+\\.)?svt\\.se/",22,[4839],[{"e":4839}],[{"v":4840}],[{"c":4841}],[{"cc":4842}],{}],[1,"synergy-net-au",2,"^https?://(www\\.)?synergy\\.net\\.au/",22,[4843],[{"e":4844}],[{"v":4845}],[{"c":4846}],[{"cc":4847}],{}],[1,"tcl.com",2,"^https?://(www\\.)?tcl\\.com/",22,[4848],[{"e":4849}],[{"v":4849}],[{"if":{"e":4850},"then":[{"retry":5,"c":4850}],"else":[{"retry":5,"c":4851}]}],[{"timeout":2000,"check":"none","wv":4849}],{}],[1,"teacherspensions.co.uk",2,"^https?://(www\\.)?teacherspensions\\.co\\.uk/",10,[4852],[{"e":4853}],[{"v":4852}],[{"c":4853},{"wv":4854},{"all":true,"optional":true,"k":4855},{"k":4854}],[{"cc":4856}],{}],[1,"teapuesto",2,"^https?://(\\w+\\.)?teapuesto\\.pe/",22,[4857],[{"e":4858}],[{"v":4858}],[{"c":4858},{"c":4859},{"check":"none","wv":4857}],[{"cc":4860}],{}],[1,"teeshoppen",2,"^https?://(www\\.)?teeshoppen\\.(se|dk|no|fi|de|nl|com|co\\.uk|fr|at)/",22,[4861],[{"e":4862}],[{"v":4863}],[{"retry":3,"retryInterval":1000,"c":4862},{"check":"none","wv":4861}],[{"cc":4864},{"cc":4865}],{}],[1,"telcel",1,"^https?://(www\\.)?telcel\\.com/",22,[4866],[{"e":4867}],[{"v":4866}],[{"h":4866}],[],{}],[1,"telegram-im",2,"^https?://(www\\.)?(telegram\\.im|telegramcn\\.org\\.cn|telegramim\\.ru)/",22,[4868],[{"e":4869}],[{"v":4868}],[{"c":4868}],[{"check":"none","v":4868}],{}],[1,"temu",2,"^https://([a-z0-9-]+\\.)?temu\\.com/",22,[],[{"e":4870}],[{"v":4870}],[{"c":4871}],[{"wait":500},{"cc":4872}],{}],[1,"tesco",0,"^https://(www\\.)?tesco\\.com/",22,[4873],[{"e":4873}],[{"v":4873}],[{"w":2534},{"c":4874}],[{"cc":4875}],{}],[1,"tesla",2,"^https://(www\\.)?tesla\\.com/",10,[],[{"e":328}],[{"v":328}],[{"c":4876}],[{"cc":4877}],{}],[1,"texas.gov",2,"^https?://(www\\.)?texas\\.gov/",22,[4878],[{"e":4879}],[{"check":"any","v":4880}],[{"if":{"v":4881},"then":[{"k":4881}],"else":[{"k":4882}]},{"check":"none","wv":4878}],[],{}],[1,"thecode",2,"^https?://(www\\.)?(thecode\\.co\\.uk|lovethesales\\.com)/",22,[4883],[{"e":4883}],[{"v":4884}],[{"c":4885},{"wv":4886},{"if":{"e":4887},"then":[{"k":4888}]},{"k":4889}],[{"wait":1000},{"cc":4890}],{}],[1,"thegrandyork",2,"^https?://(www\\.)?thegrandyork\\.co\\.uk/",22,[4891],[{"e":4892}],[{"v":4893}],[{"c":4892},{"wv":4894},{"all":true,"optional":true,"k":4895},{"k":4896}],[{"wait":500},{"cc":4897}],{}],[1,"theinfatuation",2,"^https://(www\\.)?theinfatuation\\.com",10,[3431],[{"e":4898}],[{"v":4898}],[{"c":4898}],[{"check":"none","v":3431}],{}],[1,"thenounproject",2,"^https?://(\\w+\\.)?thenounproject\\.com/",22,[4899],[{"e":4900}],[{"check":"any","v":4900}],[{"c":4900},{"any":[{"timeout":2000,"check":"any","wv":4901},{"k":4900}]},{"check":"any","wv":4901},{"all":true,"optional":true,"k":4902},{"c":4903}],[{"cc":941},{"cc":1714}],{}],[1,"thenude",0,"^https?://(www\\.)?thenude\\.com/",10,[4904],[{"e":4904}],[{"v":4904}],[{"c":4905},{"wv":4906},{"if":{"e":4907},"then":[{"k":4907},{"timeout":1000,"c":4908}]},{"if":{"e":4907},"then":[{"k":4907},{"timeout":1000,"c":4908}]},{"if":{"e":4907},"then":[{"k":4907},{"timeout":1000,"c":4908}]},{"if":{"e":4907},"then":[{"k":4907},{"timeout":1000,"c":4908}]},{"k":4909},{"check":"none","timeout":3000,"wv":4904}],[{"cc":2538},{"cc":4910}],{}],[1,"therealest",2,"^https?://([a-z0-9-]+\\.)?therealest\\.com/",22,[4911],[{"e":4911}],[{"v":4911}],[{"c":4912},{"c":4913},{"w":4914},{"c":4915}],[{"cc":941}],{}],[1,"thomsonlocal.com",2,"^https?://(www\\.)?thomsonlocal\\.com/",22,[3365],[{"e":4916}],[{"v":4917}],[{"c":4916}],[{"cc":4918}],{}],[1,"tinder",2,"^https?://(www\\.)?tinder\\.com/",22,[4919],[{"e":4919}],[{"v":4919}],[{"c":4920},{"c":4921}],[{"check":"none","timeout":2000,"wv":4919}],{}],[1,"tineye",1,"^https://(www\\.)?tineye\\.com/",22,[4922],[{"e":4922}],[{"v":4922}],[{"h":4922}],[{"check":"none","v":4922}],{}],[1,"tiresize.com",0,"^https?://(www\\.)?tiresize\\.com/",22,[4923],[{"e":4924}],[{"v":4923}],[{"c":4924},{"check":"none","timeout":2000,"wv":4923}],[{"cc":4925}],{}],[1,"tk-aerztefuehrer.de",0,"^https?://(www\\.)?tk-aerztefuehrer\\.de/",10,[4926],[{"e":4926}],[{"v":4926}],[{"c":4927}],[{"cc":4928}],{}],[1,"tlc-direct",2,"^https?://(\\w+\\.)?tlc-direct\\.co\\.uk/",22,[612],[{"e":4929},{"e":4930}],[{"v":612}],[{"c":4931},{"if":{"e":4932},"then":[{"k":4933}]},{"if":{"e":3343},"then":[{"k":3344}]},{"c":4934}],[{"cc":4935}],{}],[1,"todostuslibros",2,"^https?://(www\\.)?todostuslibros\\.com/",22,[4936],[{"e":4937}],[{"v":4936}],[{"c":4938},{"wv":4937},{"if":{"e":4939},"then":[{"k":4940}]},{"if":{"e":4941},"then":[{"k":4942}]},{"k":4937}],[{"cc":4943},{"negated":true,"cc":4944}],{}],[1,"toho-one.com",2,"^https?://www\\.toho-one\\.com/",22,[],[{"e":4945}],[{"v":4945}],[{"c":4946},{"waitFor":["xpath///div[contains(@class, 'fixed') and .//button[normalize-space()='設定を保存する']]","input[type=checkbox]:checked:not(:disabled)"]},{"click":["xpath///div[contains(@class, 'fixed') and .//button[normalize-space()='設定を保存する']]","input[type=checkbox]:checked:not(:disabled)"],"all":true},{"c":4947}],[{"timeout":1000,"check":"none","wv":4945}],{}],[1,"tohotheater-jp",2,"^https?://(?:[^/]+\\.)?tohotheater\\.jp/",22,[4948],[{"e":4949}],[{"v":4948}],[{"c":4949},{"c":4950},{"c":4951},{"c":4952},{"c":4953},{"c":4954}],[{"cc":4955},{"cc":4956}],{}],[1,"topcv",2,"^https?://(www\\.)?topcv\\.vn/",22,[4957],[{"e":4957}],[{"v":4958}],[{"c":4959},{"w":4960},{"k":4961},{"k":4962},{"retry":2,"retryInterval":1000,"c":4963},{"check":"none","wv":4960}],[{"check":"none","v":4958}],{}],[1,"tradecalculator.co.uk",2,"^https?://(www\\.)?tradecalculator\\.co\\.uk/",22,[],[{"e":4964}],[{"v":4964}],[{"if":{"e":4965},"then":[{"k":4965},{"timeout":1000,"w":4966}]},{"c":4967}],[{"check":"none","timeout":1000,"wv":4964}],{}],[1,"truecar",1,"^https://(www\\.)?truecar\\.com/",22,[4968],[{"e":4969}],[{"v":4969}],[{"h":4968}],[],{}],[1,"tu-darmstadt",2,"^https?://([\\w-]+\\.)*tu-darmstadt\\.de/",22,[],[{"e":4970}],[{"v":4971}],[{"if":{"e":4972},"then":[{"k":4973}]},{"if":{"e":4974},"then":[{"k":4975}]},{"retry":3,"retryInterval":500,"c":4971}],[{"cc":1387},{"negated":true,"cc":4976}],{}],[1,"tullys-jp",1,"^https?://(\\w+\\.)?tullys\\.co\\.jp/",22,[4977],[{"e":4978}],[{"v":4977}],[{"h":4977}],[{"check":"none","v":4977}],{}],[1,"turkishairlines.com",2,"^https?://(\\w+\\.)?turkishairlines\\.com/",22,[4979],[{"e":4980}],[{"v":4981}],[{"c":4981}],[{"cc":4982}],{}],[1,"tusclasesparticulares.com",2,"^https?://(www\\.)?tusclasesparticulares\\.com/",22,[4983],[{"e":4983}],[{"v":4983}],[{"retry":5,"retryInterval":500,"c":4984},{"check":"none","timeout":2000,"wv":4983}],[{"cc":4985}],{}],[1,"tutosurexcel",2,"^https?://(\\w+\\.)?tutosurexcel\\.com/",22,[4986],[{"e":4986}],[{"v":4986}],[{"c":4987},{"wv":4988},{"optional":true,"k":4989},{"k":4990}],[{"check":"none","timeout":2000,"wv":4986}],{}],[1,"tutu-ru",1,"^https?://([a-z0-9-]+\\.)?tutu\\.ru/",22,[4991],[{"e":4991}],[{"v":4991}],[{"h":4991}],[{"check":"none","v":4991}],{}],[1,"tvp",0,"^https?://(\\w+\\.)?tvp\\.pl/",10,[4992],[{"e":4993}],[{"v":4993}],[{"c":4994},{"w":4995},{"if":{"e":4996},"then":[{"k":4997}]},{"k":4995},{"check":"none","timeout":2000,"optional":true,"wv":4993}],[{"cc":4998}],{}],[1,"twitch.tv",2,"^https?://([\\w-]+\\.)?twitch\\.tv/",22,[4999],[{"e":5000}],[{"v":5000}],[{"if":{"e":5001},"then":[{"retry":3,"retryInterval":1000,"c":5002},{"check":"none","wv":5000}],"else":[{"c":5003},{"w":5004},{"all":true,"optional":true,"k":5005},{"c":5006},{"check":"none","wv":5007}]}],[],{}],[1,"ub-hu-berlin",2,"^https?://(www\\.)?ub\\.hu-berlin\\.de/",22,[],[{"e":5008}],[{"v":5009}],[{"c":5010}],[{"cc":5011}],{}],[1,"ubisoft.com",2,"^https?://(\\w+\\.)?ubisoft\\.com/",22,[3734,5012],[{"e":5013}],[{"check":"any","v":5014}],[{"if":{"e":5015},"then":[{"c":5015}],"else":[{"c":5016},{"c":5017}]}],[{"cc":5018},{"cc":5019}],{}],[1,"udg.edu",0,"^https?://(\\w+\\.)?udg\\.edu/",22,[3230],[{"e":5020}],[{"v":3230}],[{"c":5021},{"wv":5022},{"all":true,"optional":true,"k":5023},{"retry":3,"retryInterval":500,"c":5024}],[{"cc":5025}],{}],[1,"uhcprovider",2,"^https?://(www\\.)?uhc(provider|dental)\\.com/",22,[5026],[{"e":5027}],[{"v":5026}],[{"c":5028}],[{"check":"none","timeout":2000,"wv":5026}],{}],[1,"unian",2,"^https?://(www\\.)?unian\\.net/",22,[],[{"e":5029}],[{"v":5029}],[{"c":5030}],[{"check":"none","v":5029}],{}],[1,"unicourt",1,"^https://(www\\.)?unicourt\\.com/",22,[3383],[{"e":3383}],[{"v":3383}],[{"h":3383}],[],{}],[1,"unitedconsumers.com",2,"^https?://(www\\.)?unitedconsumers\\.com/",22,[5031],[{"e":5032}],[{"v":5031}],[{"retry":10,"retryInterval":500,"c":5033},{"check":"none","wv":5031}],[{"cc":5034}],{}],[1,"unitedutilities",2,"^https?://(www\\.)?unitedutilities\\.com/",10,[5035],[{"e":5036}],[{"v":5037}],[{"c":5036},{"wv":5038},{"optional":true,"k":5039},{"optional":true,"k":5040},{"k":5038}],[{"cc":5041},{"cc":5042}],{}],[1,"unive-nl",0,"^https?://(?:[^/]+\\.)?unive\\.nl/",10,[5043],[{"e":5044}],[{"v":5043}],[{"c":5045}],[{"check":"none","timeout":2000,"wv":5043}],{}],[1,"unive.it",0,"^https?://(\\w+\\.)?unive\\.it/",22,[5046],[{"e":5047}],[{"any":[{"v":5047},{"negated":true,"cc":5048}]}],[{"timeout":15000,"wv":5047},{"retry":3,"retryInterval":500,"c":5047}],[{"cc":5048},{"negated":true,"cc":5049},{"negated":true,"cc":5050}],{}],[1,"uregina",1,"^https?://(\\w+\\.)?uregina\\.ca/",22,[5051],[{"e":5052}],[{"v":5051}],[{"h":5051}],[{"check":"none","v":5051}],{}],[1,"urvaerket",2,"^https?://(www\\.)?(urvaerket\\.dk|uret\\.se|urverket\\.no|laatukellot\\.fi|thewatchagency\\.com)/",22,[5053],[{"e":5054}],[{"v":5054}],[{"c":5055}],[{"cc":4935}],{}],[1,"usherbrooke",2,"^https?://(\\w+\\.)?usherbrooke\\.ca/",22,[5056],[{"e":5057}],[{"v":340}],[{"c":5058},{"wv":5059},{"if":{"e":3343},"then":[{"k":3344}]},{"if":{"e":5060},"then":[{"k":5061}]},{"retry":3,"retryInterval":600,"c":5059},{"check":"none","wv":5062}],[],{}],[1,"uswitch.com",2,"^https://(www\\.)?uswitch\\.com/",10,[5063],[{"e":5064}],[{"v":5064}],[{"c":5065}],[],{}],[1,"uttings.co.uk",2,"^https?://(www\\.)?uttings\\.co\\.uk/",22,[1010,5066],[{"e":5067}],[{"v":5067}],[{"c":5067},{"waitForVisible":["#colorbox iframe.cboxIframe","#cookie_notice_save"],"timeout":10000},{"click":["#colorbox iframe.cboxIframe",".cookie-field input[type=checkbox]:checked:not(:disabled)"],"all":true,"optional":true},{"waitForThenClick":["#colorbox iframe.cboxIframe","#cookie_notice_save"],"timeout":10000,"retry":5,"retryInterval":1000}],[{"cc":5068}],{}],[1,"uwv-nl",0,"^https?://(?:www\\.)?uwv\\.nl/",10,[5069],[{"e":5069}],[{"v":5070}],[{"c":5070}],[{"check":"none","timeout":2000,"wv":5070}],{}],[1,"vantilburgonline",2,"^https?://(www\\.)?vantilburgonline\\.nl/",22,[],[{"e":5071}],[{"v":5071}],[{"c":5072},{"c":5073},{"c":5074}],[{"cc":5075}],{}],[1,"vardgivarguiden.se",2,"^https?://(\\w+\\.)?vardgivarguiden\\.se/",22,[5076],[{"e":5077}],[{"v":5077}],[{"wv":5077},{"all":true,"optional":true,"k":5078},{"c":5077}],[{"cc":5079}],{}],[1,"vd-ch",0,"^https?://(\\w+\\.)?vd\\.ch/",22,[],[{"e":5080}],[{"v":5080}],[{"c":5080}],[{"cc":5081}],{}],[1,"venngage.com",2,"^https?://(\\w+\\.)?venngage\\.com/",22,[5082,5083],[{"e":5084},{"v":5085}],[{"v":5085}],[{"c":5084},{"c":5086}],[{"cc":5087}],{}],[1,"vgn.de",2,"^https?://(\\w+\\.)?vgn\\.de/",22,[5088],[{"e":5089}],[{"v":5090}],[{"if":{"e":5091},"then":[{"all":true,"k":5091}]},{"c":5089},{"check":"none","timeout":2000,"wv":5090}],[{"cc":5092},{"negated":true,"cc":5093}],{}],[1,"viabcp",2,"^https?://(www\\.)?viabcp\\.com/",22,[5094],[{"e":5095}],[{"v":5096}],[{"c":5096},{"c":5097}],[{"cc":5098},{"cc":5099}],{}],[1,"vinnies-org-au",1,"^https?://(\\w+\\.)?vinnies\\.org\\.au/",22,[5100],[{"e":5101}],[{"v":5100}],[{"h":5100}],[],{}],[1,"vinnova-se",2,"^https?://(www\\.)?vinnova\\.se/",22,[5102],[{"e":5103}],[{"v":5103}],[{"c":5104},{"wv":5105},{"if":{"e":5106},"then":[{"k":5106}]},{"c":5107}],[{"cc":5108}],{}],[1,"vmock",2,"^https?://(\\w+\\.)?vmock\\.com/",22,[5109,5110],[{"e":5111}],[{"v":5111}],[{"c":5111},{"c":5112},{"timeout":2000,"check":"none","wv":5110}],[{"cc":2640}],{}],[1,"vodafone.de",2,"^https://www\\.vodafone\\.de/",22,[5113],[{"e":5114}],[{"v":5115}],[{"k":5116}],[],{}],[1,"vogue.nl",2,"^https?://(\\w+\\.)?vogue\\.nl/",22,[5117],[{"e":5118}],[{"v":5119}],[{"if":{"e":5120},"then":[{"k":5120}]},{"c":5121}],[{"cc":5122}],{}],[1,"volvocars-com",2,"^https://([a-z0-9-]+\\.)?volvocars\\.com/",10,[5123],[{"exists":["cookie-banner#cookie-banner-host","#dialog_cookie_consent"]}],[{"visible":["cookie-banner#cookie-banner-host","#dialog_cookie_consent"]}],[{"wait":500},{"if":{"exists":["cookie-banner#cookie-banner-host","#onetrust-reject-all-handler"]},"then":[{"waitForThenClick":["cookie-banner#cookie-banner-host","#onetrust-reject-all-handler"]}],"else":[{"waitForThenClick":["cookie-banner#cookie-banner-host","#onetrust-pc-btn-handler"]},{"c":2535}]},{"waitForVisible":["cookie-banner#cookie-banner-host","#dialog_cookie_consent"],"check":"none","timeout":5000}],[{"cc":2538},{"cc":5124},{"cc":5125}],{}],[1,"vowels",1,"^https://(www\\.)?vowels\\.(net|jp)/",22,[5126],[{"e":5127}],[{"v":5128}],[{"h":5126}],[],{}],[1,"vszutphen.nl",2,"^https?://(www\\.)?vszutphen\\.nl/",22,[5129],[{"e":5129}],[{"v":5129}],[{"c":5130}],[{"check":"none","timeout":2000,"wv":5129}],{}],[1,"walmart-ca",0,"^https?://(www\\.)?walmart\\.ca/",22,[],[{"e":5131}],[{"v":5131}],[{"retry":10,"retryInterval":1000,"c":5132},{"w":5133},{"all":true,"optional":true,"k":5134},{"c":5135}],[{"check":"none","timeout":5000,"wv":5131},{"cc":5136}],{}],[1,"warszawa19115.pl",2,"^https?://(\\w+\\.)?warszawa19115\\.pl/",22,[],[{"e":5137}],[{"v":5137}],[{"c":5138},{"wv":5139},{"if":{"e":5140},"then":[{"all":true,"k":5140}]},{"k":5139}],[{"check":"none","timeout":3000,"wv":5141}],{}],[1,"web-rewind.com",0,"^https?://(www\\.)?web-rewind\\.com/",22,[],[{"e":5142}],[{"v":5142}],[{"all":true,"timeout":500,"optional":true,"c":5143},{"c":5142}],[],{}],[1,"welcome-city-yokohama",1,"^https?://(www\\.)?welcome\\.city\\.yokohama\\.jp/",22,[677],[{"e":678}],[{"v":678}],[{"h":677},{"timeout":8000,"optional":true,"w":3203},{"if":{"e":3203},"then":[{"if":{"e":1250},"then":[{"c":1250}]},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[],{}],[1,"westminster.ac.uk",2,"^https?://(\\w+\\.)?westminster\\.ac\\.uk/",22,[5144],[{"e":5145}],[{"v":5146}],[{"c":5147},{"wv":5148},{"all":true,"optional":true,"k":5149},{"k":5148}],[{"cc":5150},{"cc":5151}],{}],[1,"what3words",2,"^https?://(\\w+\\.)?what3words\\.com/",22,[],[{"e":5152}],[{"check":"any","v":5152}],[{"if":{"e":5153},"then":[{"k":5153},{"c":5154}],"else":[{"k":5155},{"c":5156}]},{"timeout":4000,"optional":true,"wv":2387},{"if":{"v":2387},"then":[{"k":1250},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[{"any":[{"cc":4935},{"cc":5157}]}],{}],[1,"wildling-com",1,"^https://(www\\.)?wildling\\.com/",22,[5158],[{"e":5159}],[{"v":5159}],[{"h":5158}],[],{}],[1,"wojsko-polskie-pl",1,"^https?://(www\\.)?wojsko-polskie\\.pl/",22,[5160],[{"e":5161}],[{"v":5160}],[{"h":5160}],[],{}],[1,"xe.com",2,"^https?://(www\\.)?xe\\.com/",22,[5162,5163],[{"e":5164}],[{"v":5164}],[{"retry":3,"retryInterval":500,"c":5165},{"wv":5166},{"c":5167}],[{"cc":5168}],{}],[1,"xhamster-eu",2,"^https://(\\w+\\.)?(xhamster\\d*\\.(com|desi)|xh(wide|open|access|vid|fanclub|stream|name|spot)\\d*\\.com)/",22,[5169],[{"e":5170}],[{"v":5170}],[{"wv":5171},{"wait":500},{"k":5171},{"optional":true,"h":5172}],[],{}],[1,"xhamster-us",1,"^https://(\\w+\\.)?(xhamster\\d*\\.(com|desi)|xh(wide|open|access|vid|fanclub|stream|name|spot)\\d*\\.com)/",22,[5173],[{"e":5173}],[{"v":5174}],[{"h":5173}],[],{}],[1,"xlbygg.se",2,"^https?://(\\w+\\.)?xlbygg\\.se/",22,[],[{"e":5175}],[{"v":5176}],[{"c":5177},{"wv":5178},{"all":true,"optional":true,"k":5179},{"k":5175}],[{"cc":5180}],{}],[1,"xtb",2,"^https?://(www\\.)?xtb\\.com/",22,[5181,4511],[{"e":5182}],[{"v":5181}],[{"c":5183},{"wv":5184},{"all":true,"optional":true,"k":5185},{"k":5184}],[{"check":"none","wv":5181},{"cc":5186}],{}],[1,"xvideos",2,"^https://[a-z]*\\.xvideos\\.com/",22,[],[{"e":2822}],[{"v":2823}],[{"c":2824}],[],{}],[1,"yachtclubgames.com",2,"^https?://(www\\.)?yachtclubgames\\.com/",22,[5187],[{"e":5187}],[{"v":5187}],[{"c":5188}],[{"timeout":1000,"check":"none","wv":5187}],{}],[1,"Yahoo",2,"^https://consent\\.yahoo\\.com/v2/",22,[2446],[{"e":5189}],[{"v":5189}],[{"c":5190}],[],{}],[1,"ynjn",2,"^https?://(www\\.)?ynjn\\.jp/",22,[5191],[{"e":5191}],[{"v":5192}],[{"c":5193}],[{"timeout":1000,"check":"none","wv":5192}],{}],[1,"yourspares",2,"^https?://(www\\.)?yourspares\\.co\\.uk/",22,[5194,5195],[{"e":5196}],[{"v":5194}],[{"w":5197},{"k":5197},{"check":"none","wv":5194}],[{"cc":5198}],{}],[1,"yuntrack",2,"^https://(www\\.|m\\.)?yuntrack\\.com/",22,[3275],[{"e":5199}],[{"v":3275}],[{"c":5199},{"wv":5200},{"if":{"e":5201},"then":[{"all":true,"k":5201}]},{"c":5202}],[{"cc":5203}],{}],[1,"zentralruf-de",2,"^https://(www\\.)?zentralruf\\.de",22,[],[{"e":5204}],[{"v":5204}],[{"optional":true,"k":5205},{"c":5204}],[{"check":"none","timeout":2000,"wv":5204}],{}],[1,"zinio",0,"^https://(www\\.)?zinio\\.com/",22,[],[{"e":5206}],[{"v":5206}],[{"c":5207},{"c":5208}],[{"cc":5209}],{}],[1,"ziptozipmoving",2,"^https://(www\\.)?ziptozipmoving\\.com/",22,[],[{"e":5210}],[{"v":5210}],[{"c":5211},{"wv":5212},{"all":true,"optional":true,"k":5213},{"c":5214}],[{"cc":5215}],{}],[1,"zoomalia",2,"^https?://(www\\.)?zoomalia\\.\\w+/",22,[],[{"e":5216}],[{"v":5216}],[{"c":5217}],[{"cc":5218},{"cc":5219}],{}],[1,"zorgenzekerheid.nl",2,"^https?://(www\\.)?zorgenzekerheid\\.nl/",22,[5220],[{"exists":["zz-cookie-banner","zz-drawer"]}],[{"visible":["zz-cookie-banner[visible]","zz-drawer"]}],[{"waitForThenClick":["zz-cookie-banner",".footer zz-button[variant=ghost]","button"]},{"waitForVisible":["zz-cookie-banner[visible]","zz-drawer"],"check":"none"}],[{"cc":5221},{"cc":5222}],{}],[1,"zr.ru",2,"^https?://(\\w+\\.)?zr\\.ru/",22,[5223],[{"e":5224}],[{"v":5223}],[{"c":5224},{"timeout":6000,"optional":true,"w":2387},{"if":{"e":2387},"then":[{"if":{"e":1250},"then":[{"k":1250}],"else":[{"e":1251}]},{"all":true,"optional":true,"k":1252},{"optional":true,"k":1253}]}],[{"check":"none","wv":5223}],{}]],"index":{"genericRuleRange":[0,635],"frameRuleRange":[634,654],"specificRuleRange":[635,1413],"genericStringEnd":2854,"frameStringEnd":2899}} }, {"enabled":true,"autoAction":"optOut","disabledCmps":[],"enablePrehide":true,"enableCosmeticRules":true,"enableGeneratedRules":true,"enableHeuristicDetection":true,"heuristicMode":"reject","detectRetries":20,"isMainWorld":true,"prehideTimeout":2000,"enableFilterList":false,"logs":{"lifecycle":false,"rulesteps":false,"detectionsteps":false,"evals":false,"errors":false,"messages":false,"waits":false}});
"use strict";
(() => {
  var __typeError = (msg) => {
    throw TypeError(msg);
  };
  var __accessCheck = (obj, member, msg) => member.has(obj) || __typeError("Cannot " + msg);
  var __privateGet = (obj, member, getter) => (__accessCheck(obj, member, "read from private field"), getter ? getter.call(obj) : member.get(obj));
  var __privateAdd = (obj, member, value) => member.has(obj) ? __typeError("Cannot add the same private member more than once") : member instanceof WeakSet ? member.add(obj) : member.set(obj, value);
  var __privateSet = (obj, member, value, setter) => (__accessCheck(obj, member, "write to private field"), setter ? setter.call(obj, value) : member.set(obj, value), value);

  // lib/rules.ts
  var SUPPORTED_RULE_STEP_VERSION = 3;

  // lib/random.ts
  function getRandomID() {
    if (crypto && typeof crypto.randomUUID !== "undefined") {
      return crypto.randomUUID();
    }
    return Math.random().toString();
  }

  // lib/eval-handler.ts
  var Deferred = class {
    constructor(id, timeout = 1e3) {
      this.id = id;
      this.promise = new Promise((resolve, reject) => {
        this.resolve = resolve;
        this.reject = reject;
      });
      this.timer = window.setTimeout(() => {
        this.reject(new Error("timeout"));
      }, timeout);
    }
  };
  var evalState = {
    pending: /* @__PURE__ */ new Map(),
    sendContentMessage: null
  };
  function requestEval(code, snippetId) {
    if (!evalState.sendContentMessage) {
      return Promise.reject(new Error("AutoConsent is not initialized yet"));
    }
    const id = getRandomID();
    evalState.sendContentMessage({
      type: "eval",
      id,
      code,
      snippetId
    });
    const deferred = new Deferred(id);
    evalState.pending.set(deferred.id, deferred);
    return deferred.promise;
  }
  function resolveEval(id, value) {
    const deferred = evalState.pending.get(id);
    if (deferred) {
      evalState.pending.delete(id);
      deferred.timer && window.clearTimeout(deferred.timer);
      deferred.resolve(value);
    } else {
      console.warn("no eval #", id);
    }
  }

  // lib/utils.ts
  function getStyleElement(styleOverrideElementId = "autoconsent-css-rules") {
    const styleSelector = `style#${styleOverrideElementId}`;
    const existingElement = document.querySelector(styleSelector);
    if (existingElement && existingElement instanceof HTMLStyleElement) {
      return existingElement;
    } else {
      const parent = document.head || document.getElementsByTagName("head")[0] || document.documentElement;
      const css = document.createElement("style");
      css.id = styleOverrideElementId;
      parent.appendChild(css);
      return css;
    }
  }
  function getHidingStyle(method) {
    const hidingSnippet = method === "opacity" ? `opacity: 0` : `display: none`;
    return `${hidingSnippet} !important; z-index: -1 !important; pointer-events: none !important;`;
  }
  function hideElements(styleEl, selector, method = "display") {
    const rule = `${selector} { ${getHidingStyle(method)} } `;
    if (styleEl instanceof HTMLStyleElement) {
      styleEl.innerText += rule;
      return selector.length > 0;
    }
    return false;
  }
  function appendStylesheetRule(styleEl, cssRule, marker) {
    if (!(styleEl instanceof HTMLStyleElement) || cssRule.length === 0) {
      return false;
    }
    const markerComment = marker ? `/* autoconsent:${marker} */` : "";
    if (markerComment && styleEl.innerText.includes(markerComment)) {
      return true;
    }
    if (!markerComment && styleEl.innerText.includes(cssRule.trim())) {
      return true;
    }
    styleEl.innerText += `${markerComment}${markerComment ? " " : ""}${cssRule} `;
    return true;
  }
  async function waitFor(predicate, maxTimes, interval) {
    const result = await predicate();
    if (!result && maxTimes > 0) {
      return new Promise((resolve) => {
        setTimeout(async () => {
          resolve(waitFor(predicate, maxTimes - 1, interval));
        }, interval);
      });
    }
    return Promise.resolve(result);
  }
  function isElementVisible(elem) {
    if (!elem) {
      return false;
    }
    if (elem.offsetParent !== null) {
      return true;
    } else {
      const css = window.getComputedStyle(elem);
      if (css.position === "fixed" && css.display !== "none") {
        return true;
      }
    }
    return false;
  }
  function copyObject(data) {
    if (globalThis.structuredClone) {
      return structuredClone(data);
    }
    return JSON.parse(JSON.stringify(data));
  }
  function normalizeConfig(providedConfig) {
    const defaultConfig = {
      enabled: true,
      autoAction: "optOut",
      // if falsy, the extension will wait for an explicit user signal before opting in/out
      disabledCmps: [],
      enablePrehide: true,
      enableCosmeticRules: true,
      enableGeneratedRules: true,
      enableHeuristicDetection: false,
      enablePopupMutationObserver: false,
      detectRetries: 20,
      isMainWorld: false,
      prehideTimeout: 2e3,
      visualTest: false,
      logs: {
        lifecycle: false,
        rulesteps: false,
        detectionsteps: false,
        evals: false,
        errors: true,
        messages: false,
        waits: false
      },
      performanceLoggingEnabled: false,
      heuristicPopupSearchTimeout: 100,
      enableHeuristicHitTest: false,
      heuristicMode: "off"
      // heuristic disabled by default
    };
    const updatedConfig = copyObject(defaultConfig);
    for (const key of Object.keys(defaultConfig)) {
      if (typeof providedConfig[key] !== "undefined") {
        updatedConfig[key] = providedConfig[key];
      }
    }
    return updatedConfig;
  }
  function scheduleWhenIdle(callback, timeout = 500) {
    if (globalThis.requestIdleCallback) {
      requestIdleCallback(callback, { timeout });
    } else {
      setTimeout(callback, 0);
    }
  }
  function highlightNode(node) {
    const highlightedNode = node;
    if (!node.style) return;
    if (highlightedNode.__oldStyles !== void 0) {
      return;
    }
    if (node.hasAttribute("style")) {
      highlightedNode.__oldStyles = node.style.cssText;
    }
    node.style.animation = "pulsate .5s infinite";
    node.style.outline = "solid red";
    let styleTag = document.querySelector("style#autoconsent-debug-styles");
    if (!styleTag) {
      styleTag = document.createElement("style");
      styleTag.id = "autoconsent-debug-styles";
    }
    styleTag.textContent = `
      @keyframes pulsate {
        0% {
          outline-width: 8px;
          outline-offset: -4px;
        }
        50% {
          outline-width: 4px;
          outline-offset: -2px;
        }
        100% {
          outline-width: 8px;
          outline-offset: -4px;
        }
      }
    `;
    document.head.appendChild(styleTag);
  }
  function unhighlightNode(node) {
    const highlightedNode = node;
    if (!node.style || !node.hasAttribute("style")) return;
    if (highlightedNode.__oldStyles !== void 0) {
      node.style.cssText = highlightedNode.__oldStyles;
      delete highlightedNode.__oldStyles;
    } else {
      node.removeAttribute("style");
    }
  }
  function isTopFrame() {
    return window.top === window && (!globalThis.location.ancestorOrigins || globalThis.location.ancestorOrigins.length === 0);
  }

  // lib/eval-snippets.ts
  var snippets = {
    // code-based rules
    EVAL_0: () => console.log(1),
    EVAL_DIDOMI_OPT_OUT: () => {
      if (window.Didomi) {
        window.Didomi.setUserDisagreeToAll();
        return true;
      }
      return false;
    },
    EVAL_DIDOMI_TEST: () => {
      const purposes = window.Didomi?.getCurrentUserStatus?.()?.purposes;
      if (purposes) {
        return Object.values(purposes).some((p) => !p.enabled);
      }
      const disabled = window.Didomi?.getUserConsentStatusForAll?.()?.purposes?.disabled;
      return Array.isArray(disabled) && disabled.length > 0;
    },
    EVAL_CONSENTMANAGER_1: () => {
      const cmpData = window.__cmp?.("getCMPData");
      return !!cmpData && typeof cmpData === "object";
    },
    EVAL_CONSENTMANAGER_2: () => window.__cmp?.("consentStatus")?.userChoiceExists === false,
    EVAL_CONSENTMANAGER_3: () => __cmp("setConsent", 0),
    EVAL_CONSENTMANAGER_4: () => __cmp("setConsent", 1),
    EVAL_CONSENTMANAGER_5: () => __cmp("consentStatus").userChoiceExists,
    EVAL_CONSENTMANAGER_NCMP_REJECT: () => {
      if (typeof window.__npcmp !== "function") return false;
      window.__npcmp("reject");
      return true;
    },
    EVAL_CONSENTMANAGER_NCMP_ACCEPT: () => {
      if (typeof window.__npcmp !== "function") return false;
      window.__npcmp("save");
      return true;
    },
    EVAL_COOKIEBOT_1: () => !!window.Cookiebot,
    EVAL_COOKIEBOT_2: () => !window.Cookiebot.hasResponse && window.Cookiebot.dialog?.visible === true,
    EVAL_COOKIEBOT_3: () => window.Cookiebot.withdraw() || true,
    EVAL_COOKIEBOT_4: () => window.Cookiebot.hide() || true,
    EVAL_COOKIEBOT_5: () => window.Cookiebot.declined === true,
    EVAL_KLARO_1: () => {
      const config = globalThis.klaroConfig || globalThis.klaro?.getManager && globalThis.klaro.getManager().config;
      if (!config) {
        return true;
      }
      const optionalServices = (config.services || config.apps).filter((s) => !s.required).map((s) => s.name);
      if (klaro && klaro.getManager) {
        const manager = klaro.getManager();
        return optionalServices.every((name) => !manager.consents[name]);
      } else if (klaroConfig && klaroConfig.storageMethod === "cookie") {
        const cookieName = klaroConfig.cookieName || klaroConfig.storageName;
        const consents = JSON.parse(
          decodeURIComponent(
            document.cookie.split(";").find((c) => c.trim().startsWith(cookieName)).split("=")[1]
          )
        );
        return Object.keys(consents).filter((k) => optionalServices.includes(k)).every((k) => consents[k] === false);
      }
    },
    EVAL_KLARO_OPEN_POPUP: () => {
      klaro.show(void 0, true);
    },
    EVAL_KLARO_TRY_API_OPT_OUT: () => {
      if (window.klaro && typeof klaro.show === "function" && typeof klaro.getManager === "function") {
        try {
          klaro.getManager().changeAll(false);
          klaro.getManager().saveAndApplyConsents();
          return true;
        } catch (e) {
          console.warn(e);
          return false;
        }
      }
      return false;
    },
    EVAL_ONETRUST_1: () => window.OnetrustActiveGroups.split(",").filter((s) => s.length > 0).length <= 1,
    EVAL_TRUSTARC_TOP: () => window && window.truste && window.truste.eu.bindMap.prefCookie === "0",
    EVAL_TRUSTARC_FRAME_TEST: () => window && window.QueryString && window.QueryString.preferences === "0",
    EVAL_TRUSTARC_FRAME_GTM: () => window && window.QueryString && window.QueryString.gtm === "1",
    // declarative rules
    EVAL_ADOPT_TEST: () => !!localStorage.getItem("adoptConsentMode"),
    EVAL_ADULTFRIENDFINDER_TEST: () => !!localStorage.getItem("cookieConsent"),
    EVAL_AYLO_COOKIE_MANAGER_READY: () => !!(window.wl_cookie_consent_manager || window._Cookie_Consent_Manager_brand),
    EVAL_BAHN_TEST: () => utag.gdpr.getSelectedCategories().length === 1,
    // the close handler listens for mouseup, which element.click() does not dispatch
    EVAL_BING_NOTICE_CLOSE: () => {
      const close = document.querySelector("#bnp_ttc_close");
      close.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, cancelable: true, view: window }));
      close.click();
      return true;
    },
    EVAL_BIGCOMMERCE_CONSENT_MANAGER_DETECT: () => !!(window.consentManager && window.consentManager.version),
    EVAL_BORLABS_0: () => !JSON.parse(
      decodeURIComponent(
        document.cookie.split(";").find((c) => c.indexOf("borlabs-cookie") !== -1).split("=", 2)[1]
      )
    ).consents.statistics,
    EVAL_CC_BANNER2_0: () => !!document.cookie.match(/sncc=[^;]+D%3Dtrue/),
    // the close icon is an SVG, which has no click() method
    EVAL_COOKIE_POPUP_CLOSE: () => document.querySelector("#cookie-popup #close-cookies").dispatchEvent(new MouseEvent("click", { bubbles: true })) || true,
    EVAL_COOKIE_LAW_INFO_0: () => {
      if (CLI.disableAllCookies) CLI.disableAllCookies();
      if (CLI.reject_close) CLI.reject_close();
      document.body.classList.remove("cli-barmodal-open");
      return true;
    },
    EVAL_COOKIE_LAW_INFO_DETECT: () => !!window.CLI,
    EVAL_COOKIEFIRST_0: () => ((o) => o.performance === false && o.functional === false && o.advertising === false)(
      JSON.parse(
        decodeURIComponent(
          document.cookie.split(";").find((c) => c.indexOf("cookiefirst") !== -1).trim()
        ).split("=")[1]
      )
    ),
    EVAL_COOKIEFIRST_1: () => document.querySelectorAll("button[data-cookiefirst-accent-color=true][role=checkbox]:not([disabled])").forEach((i) => i.getAttribute("aria-checked") === "true" && i.click()) || true,
    EVAL_COOKIEINFORMATION_0: () => CookieInformation.declineAllCategories() || true,
    EVAL_COOKIEINFORMATION_1: () => CookieInformation.submitAllCategories() || true,
    // banner button order and meaning are configurable per site, so set the consent levels through the public API
    EVAL_COOKIEREPORTS_OPT_OUT: () => {
      const cr = window._cookiereports;
      if (typeof cr?.saveConsent !== "function") return false;
      cr.saveConsent({ 1: true, 2: false, 3: false, 4: false, 5: false });
      cr.processConsent("banner", { trigger: "ok" });
      cr.hideBanner();
      return true;
    },
    EVAL_COOKIEREPORTS_OPT_IN: () => {
      const cr = window._cookiereports;
      if (typeof cr?.saveConsent !== "function") return false;
      cr.saveConsent({ 1: true, 2: true, 3: true, 4: true, 5: true });
      cr.processConsent("banner", { trigger: "ok" });
      cr.hideBanner();
      return true;
    },
    EVAL_COOKIEREPORTS_TEST: () => {
      const levels = window._cookiereports?.loadConsent?.();
      return !!levels && Object.keys(levels).length > 0 && Object.values(levels).every((v) => !v);
    },
    // turn the single-button form into a decline submission, same fields as the CMP's own decline form
    EVAL_EE_CONSENT_DECLINE_0: () => document.querySelectorAll('#cookieConsentFormAccept input[name^="ee:cookies_"]').forEach((i) => i.value = "n") || true,
    EVAL_ETSY_0: () => document.querySelectorAll(".gdpr-overlay-body input").forEach((toggle) => {
      toggle.checked = false;
    }) || true,
    EVAL_ETSY_1: () => document.querySelector(".gdpr-overlay-view button[data-wt-overlay-close]").click() || true,
    EVAL_EZOIC_0: () => ezCMP.handleAcceptAllClick(),
    EVAL_FIDES_DETECT_POPUP: () => window.Fides?.initialized,
    // Zero while the embedding page still keeps the consent iframe collapsed.
    EVAL_IFRAME_SHOWN: () => window.innerHeight > 0,
    EVAL_IUBENDA_0: () => document.querySelectorAll(".purposes-item input[type=checkbox]:not([disabled])").forEach((x) => {
      if (x.checked) x.click();
    }) || true,
    EVAL_IUBENDA_1: () => !!document.cookie.match(/_iub_cs-\d+=/),
    EVAL_KROWN_COOKIE_BANNER_TEST: () => localStorage.getItem("krown-cookie-banner") === "true",
    // the decline handler listens for mouseup/touchend, which element.click() does not dispatch
    EVAL_LETHPOLYTECH_DECLINE: () => document.querySelector(".consent-banner .cookie-decline").dispatchEvent(new MouseEvent("mouseup", { bubbles: true, cancelable: true, view: window })) || true,
    EVAL_MICROSOFT_0: () => Array.from(document.querySelectorAll("div > button")).filter((el) => el.innerText.match("Reject|Ablehnen"))[0].click() || true,
    EVAL_MICROSOFT_1: () => Array.from(document.querySelectorAll("div > button")).filter((el) => el.innerText.match("Accept|Annehmen"))[0].click() || true,
    EVAL_MICROSOFT_2: () => !!document.cookie.match("MSCC|GHCC"),
    EVAL_MOOVE_0: () => document.querySelectorAll("#moove_gdpr_cookie_modal input").forEach((i) => {
      if (!i.disabled) i.checked = i.name === "moove_gdpr_strict_cookies" || i.id === "moove_gdpr_strict_cookies";
    }) || true,
    EVAL_NHNIEUWS_TEST: () => !!localStorage.getItem("psh:cookies-seen"),
    EVAL_OSANO_DETECT: () => !!window.Osano?.cm?.dialogOpen,
    EVAL_PANDECTES_TEST: () => document.cookie.includes("_pandectes_gdpr=") && JSON.parse(
      atob(
        document.cookie.split(";").find((s) => s.trim().startsWith("_pandectes_gdpr")).split("=")[1]
      )
    ).status === "deny",
    EVAL_POSTHOG_TEST: () => localStorage.getItem("cookie_consent") === "acknowledged",
    EVAL_POVR_GOBACK: () => window.history.back() || true,
    EVAL_PUBTECH_0: () => document.cookie.includes("euconsent-v2") && (document.cookie.match(/.YAAAAAAAAAAA/) || document.cookie.match(/.aAAAAAAAAAAA/) || document.cookie.match(/.YAAACFgAAAAA/)),
    EVAL_SHOPIFY_TEST: () => document.cookie.includes("gdpr_cookie_consent=0") || document.cookie.includes("_tracking_consent=") && JSON.parse(
      decodeURIComponent(
        document.cookie.split(";").find((s) => s.trim().startsWith("_tracking_consent")).split("=")[1]
      )
    ).purposes.a === false,
    EVAL_SIRDATA_UNBLOCK_SCROLL: () => {
      document.documentElement.classList.forEach((cls) => {
        if (cls.startsWith("sd-cmp-")) document.documentElement.classList.remove(cls);
      });
      return true;
    },
    EVAL_SOURCEPOINT_RESTORE_SCROLL: () => {
      const root = document.documentElement;
      const saved = root.dataset.previousScrollY;
      if (saved && saved !== "null") {
        root.dataset.previousScrollY = "null";
        const y = -parseInt(saved, 10);
        if (y > 0 && window.scrollY === 0) {
          const behavior = root.style.scrollBehavior;
          root.style.scrollBehavior = "auto";
          window.scrollTo(0, y);
          root.style.scrollBehavior = behavior;
        }
      }
      window.addEventListener("pagehide", () => {
        if (root.dataset.previousScrollY) root.dataset.previousScrollY = "null";
      });
      return true;
    },
    EVAL_STEAMPOWERED_0: () => JSON.parse(
      decodeURIComponent(
        document.cookie.split(";").find((s) => s.trim().startsWith("cookieSettings")).split("=")[1]
      )
    ).preference_state === 2,
    EVAL_TARTEAUCITRON_0: () => tarteaucitron.userInterface.respondAll(false) || true,
    EVAL_TARTEAUCITRON_1: () => tarteaucitron.userInterface.respondAll(true) || true,
    EVAL_TARTEAUCITRON_2: () => document.cookie.match(/tarteaucitron=[^;]*/)?.[0].includes("false"),
    EVAL_TEALIUM_0: () => typeof window.utag !== "undefined" && typeof utag.gdpr === "object",
    EVAL_TEALIUM_1: () => utag.gdpr.setConsentValue(false) || true,
    EVAL_TEALIUM_DONOTSELL: () => utag.gdpr.dns?.setDnsState(false) || true,
    EVAL_TEALIUM_2: () => utag.gdpr.setConsentValue(true) || true,
    EVAL_TEALIUM_3: () => utag.gdpr.getConsentState() !== 1,
    EVAL_TEALIUM_DONOTSELL_CHECK: () => utag.gdpr.dns?.getDnsState() !== 1,
    // 0 means no stored decision; otherwise the user reopened the prompt themselves
    EVAL_TEALIUM_NO_DECISION: () => utag.gdpr.getConsentState() === 0,
    EVAL_TESTCMP_STEP: () => !!document.querySelector("#reject-all"),
    EVAL_TESTCMP_0: () => window.results.results[0] === "button_clicked",
    EVAL_TESTCMP_COSMETIC_0: () => window.results.results[0] === "banner_hidden",
    // Same handler the banner buttons call; which button refuses differs per template.
    EVAL_TRUSTCOMMANDER_BANNER_SHOWN: () => {
      const wrapper = document.getElementById("tc-privacy-wrapper");
      return !!wrapper && getComputedStyle(wrapper).visibility !== "hidden";
    },
    EVAL_TRUSTCOMMANDER_OPTIN: () => {
      if (typeof window.tC?.privacy?.clickBanner !== "function") return false;
      window.tC.privacy.clickBanner("optin");
      return true;
    },
    EVAL_TRUSTCOMMANDER_OPTOUT: () => {
      if (typeof window.tC?.privacy?.clickBanner !== "function") return false;
      window.tC.privacy.clickBanner("optout");
      return true;
    },
    EVAL_USERCENTRICS_API_0: () => typeof UC_UI === "object",
    EVAL_USERCENTRICS_API_1: () => !!UC_UI.closeCMP(),
    EVAL_USERCENTRICS_API_2: () => !!UC_UI.denyAllConsents(),
    EVAL_USERCENTRICS_API_3: () => !!UC_UI.acceptAllConsents(),
    EVAL_USERCENTRICS_API_4: () => !!UC_UI.closeCMP(),
    EVAL_USERCENTRICS_API_5: () => UC_UI.areAllConsentsAccepted() === true,
    EVAL_USERCENTRICS_API_6: () => UC_UI.areAllConsentsAccepted() === false,
    EVAL_WBD_LTP_CLOSE: () => document.querySelector("dialog#ltp-dialog").close() || true,
    EVAL_ZOHO_TEST: () => localStorage.getItem("zglobal_Acookie_optOut") === "3"
  };
  function getFunctionBody(snippetFunc) {
    const snippetStr = snippetFunc.toString();
    return `(${snippetStr})()`;
  }

  // lib/heuristic-patterns.ts
  var patternOf = (p) => p instanceof RegExp ? p : p.pattern;
  var BY_CONTINUING_PRIVACY = /(?:by continuing.{0,100}privacy)|(?:privacy.{0,100}by continuing)/gi;
  var USE_OF_COOKIES = /use of cookies/gi;
  var UTILISATION_DES_COOKIES = /utilisation.{0,100}des.{0,100}cookies/gi;
  var ACCEPTEZ_UTILISATION = /acceptez.{0,100}l.{0,100}utilisation/gi;
  var VERWENDUNG_VON_COOKIES = /verwendung.{0,100}von.{0,100}cookies/gi;
  var DE_COOKIE_VERB = /\b(?:nutzen|nutzt|verwenden|verwendet|setzen|setzt|benutzen|benutzt|speichert|platzieren)\b(?: \S+){0,4} cookies\b/gi;
  var GEBRUIK_VAN_COOKIES = /gebruik.{0,100}van.{0,100}cookies/gi;
  var USO_DEI_COOKIE = /\b(?:uso|utilizzo) dei cookies?\b/gi;
  var ANVANDNING_AV_COOKIES = /\b(?:användning|användningen|användandet) av (?:\S+ )?(?:cookies|kakor)\b/gi;
  var DE_THIS_SITE_COOKIES = /\b(?:unsere|diese)[rs]? (?:web)?(?:seite|site)\b.{0,100}cookies/gi;
  var DE_SITE_USES_COOKIES = /\b(?:seite|site)\b.{0,100}\b(?:nutzt|benutzt)\b.{0,100}cookies/gi;
  var DETECT_PATTERNS = [
    // no bare "accept all" / "reject all" labels in any language: page content with bulk actions has them too
    /accept cookies/gi,
    /only necessary cookies/gi,
    // "only necessary" is probably too broad
    /(?:by continuing.{0,100}cookie)|(?:cookie.{0,100}by continuing)/gi,
    /\bby using (?:this|our) (?:web)?site\b.{0,100}cookie/gi,
    // "By clicking 'Accept all', you agree to the storing of cookies …"
    /\bby clicking\b.{0,80}?\byou (?:allow|accept|agree|consent)\w*\b.{0,100}?\b(?:cookies?|technologies)\b/gi,
    // button labels count only with the cookie noun: bare "accept all" / "reject all" also label bulk actions in page content
    /accept all cookies/gi,
    /\breject non-(?:essential|necessary)\b/gi,
    /\bwhich (?:types? of )?cookies (?:that )?you (?:accept|allow|want)\b/gi,
    /\bstores? cookies on your (?:device|computer|browser)\b/gi,
    /\byour consent to (?:collect|use|store|process|set)\b/gi,
    /\byou agree to (?:our |the )?cookie use\b/gi,
    /\bblocking some types of cookies\b/gi,
    // consent management platform footers
    /\bpowered by usercentrics\b|\b(?:realisiert mit|realized with) klaro\b/gi,
    BY_CONTINUING_PRIVACY,
    // up to two qualifiers are common: "optional", "essential", "analytics", "google analytics", "third party", ...
    // singular too, but not "cookie-free"
    /we (?:also )?(?:use|serve)(?: \w+){0,2} cookies?\b(?!-)/gi,
    /\bwe use (?:\S+ )?cookie files\b/gi,
    // consent asked as a question: "can I use cookies to …?", "allow analytics cookies?"
    /\b(?:can|may) (?:i|we) use (?:\S+ ){0,2}cookies\b/gi,
    /\ballow (?:\S+ )?cookies\?/gi,
    /we are using cookies/gi,
    USE_OF_COOKIES,
    /website uses cookies to enhance your browsing experience/gi,
    /(?:this|our) (?:web)?site.{0,100}cookies/gi,
    /cookies (?:and|or) .{0,100} technologies/gi,
    /such as cookies/gi,
    /read more about.{0,100}cookies/gi,
    /consent to.{0,100}cookies/gi,
    /we and our (?:\w+ )?partners.{0,100}cookies/gi,
    /we.{0,100}store.{0,100}information.{0,100}such as.{0,100}cookies/gi,
    /store and\/or access information.{0,100}on a device/gi,
    /personalised ads and content, ad and content measurement/gi,
    // TCF wording: "store and/or access information", "and our partners ask for your consent", "we and our N partners"
    /\b(?:store|stores|storing) and\/or access(?:ing)? information\b/gi,
    /\band our partners ask for your consent\b/gi,
    /\bwe and (?:our|up to) (?:\d+ )?(?:partners|vendors)\b/gi,
    // a partner count, in each language: "our 186 partners", "unseren 107 Partnern", "nuestros 1064 socios"
    /\b(?:our|unseren|onze|nos|nuestros|i nostri) \d{2,4} (?:partners|partnern|partner|partenaires|socios|vendors|fornitori)\b/gi,
    /\b\d{2,4} iab[- ]partner/gi,
    // "technologies like cookies", in each language
    /\btechnolog(?:ies|ien|ieën|ías|ie) (?:like|such as|wie|zoals|como(?: las)?|telles que(?: les)?|come(?: i)?) cookies?\b/gi,
    /\buses (?:\S+ ){0,2}cookies\b/gi,
    /\b(?:like|want) to (?:use|set) (?:\S+ ){0,2}cookies\b/gi,
    /\b(?:optional|additional|non-essential) cookies\b/gi,
    /\bstoring of cookies\b|\bplaced cookies\b/gi,
    /\b(?:store|stores) and access (?:data|information) on your device\b|\baccess and store (?:data|information) on your device\b/gi,
    /\bwe use (?:\S+ ){1,4}cookies\b/gi,
    // US privacy notices: opt-out sentences, not the footer link labels
    /\byou (?:can|may) opt[- ]out of (?:the |this )?(?:sale|sharing|use|selling)\b/gi,
    /\b(?:if you wish to|to) opt[- ]out of the sale\b/gi,
    /\bthis website or its third[- ]party tools (?:process|use)\b/gi,
    /["“]?(?:share|sell)["”]? or ["“]?(?:sell|share)["”]? (?:your )?(?:personal )?information\b/gi,
    /\bresidents have (?:certain )?rights with regard to the sale\b/gi,
    /\bwe use technologies (?:on this website )?(?:that may )?(?:to )?collect\b/gi,
    /\bwe use third[- ]party tools to collect information\b/gi,
    // pay-or-consent walls
    /\bcontinue reading with advertising\b|\b(?:with|mit) (?:advertising|werbung) (?:and|und) tracking\b/gi,
    /\bconsent and continue\b/gi,
    // preference centres are often in the page but hidden, so popup text only
    { pattern: /\bstore or retrieve information on your browser\b|\bstockées dans votre navigateur ou récupérées\b/gi, input: "popup" },
    /\bwe have cookies\b/gi,
    /\b(?:revoke|withdraw) your consent at any time\b|\beinwilligung jederzeit widerrufen\b/gi,
    /\bwe use (?:[\w-]+ )?analytics (?:to|for)\b|\bwe use google analytics\b.{0,100}\bcookie/gi,
    /\b(?:con|senza) il (?:tuo|vostro) consenso\b/gi,
    /\baccept or (?:reject|decline) (?:all |optional |non-essential )?cookies\b/gi,
    // it might be tempting to add the patterns below, but they cause too many false positives. Don't do it :)
    // /cookies? settings/i,
    // /cookies? preferences/i,
    // FR
    /utilisons.{0,100}des.{0,100}cookies/gi,
    /des.{0,100}cookies.{0,100}pour/gi,
    /retirer.{0,100}votre.{0,100}consentement/gi,
    /et.{0,100}nos.{0,100}partenaires/gi,
    /publicités.{0,100}et.{0,100}du.{0,100}contenu/gi,
    /utilise.{0,100}des.{0,100}cookies/gi,
    /utilisent.{0,100}des.{0,100}cookies/gi,
    /stocker.{0,100}et.{0,100}ou.{0,100}accéder/gi,
    /consentement.{0,100}à.{0,100}tout.{0,100}moment/gi,
    /votre.{0,100}consentement/gi,
    UTILISATION_DES_COOKIES,
    /cookies.{0,100}ou.{0,100}technologies/gi,
    ACCEPTEZ_UTILISATION,
    /continuer sans accepter/gi,
    /(?:refuser|rejeter) tous les cookies/gi,
    // not "je refuse d'…" in a headline
    /je refuse(?! d['’e])/gi,
    /refuser et continuer/gi,
    /\ben cliquant sur\b.{0,80}?\bvous (?:acceptez|consentez)\b.{0,60}?\b(?:cookies|traceurs)\b/gi,
    /\bvous consentez\b.{0,60}\bcookies\b/gi,
    /\baccepter ou refuser (?:\S+ ){0,3}cookies\b/gi,
    /\bles cookies nous (?:sont|permettent|aident)\b/gi,
    /\btraceurs (?:optionnels|publicitaires|non essentiels)\b/gi,
    /seulement nécessaires/gi,
    /je désactive les finalités non essentielles/gi,
    /cookies essentiels uniquement/gi,
    /nécessaires uniquement/gi,
    /\b(?:stocker|stockons) et\/ou (?:accéder|accédons)\b/gi,
    /\bnos partenaires demandent votre consentement\b/gi,
    /\bconsentez à l.utilisation (?:de |des )?cookies\b|\bdépôt (?:de|des) cookies\b/gi,
    /\bles cookies nous permettent\b|\bnos partenaires et nous(?:-mêmes)?\b/gi,
    /\baccepter (?:&|et) fermer\b/gi,
    // up to two qualifiers, as in English: "nous utilisons nos propres cookies", "nous utilisons des cookies tiers"
    /\b(?:on utilise|nous utilisons)(?: \S+){0,2} cookies\b/gi,
    /\ben (?:naviguant|poursuivant)\b.{0,100}cookies/gi,
    /(?:en continuant.{0,100}cookie)|(?:cookie.{0,100}en continuant)/gi,
    /\ben (?:naviguant|poursuivant|continuant)\b.{0,100}confidentialité/gi,
    // DE
    /wir.{0,100}verwenden.{0,100}cookies/gi,
    /wir.{0,100}und.{0,100}unsere.{0,100}partner/gi,
    /zugriff auf informationen auf/gi,
    /inhalte.{0,100}messung.{0,100}von.{0,100}werbeleistung.{0,100}und/gi,
    /cookies.{0,100}und.{0,100}andere/gi,
    VERWENDUNG_VON_COOKIES,
    /wir.{0,100}nutzen.{0,100}cookies/gi,
    /verwendet.{0,100}cookies/gi,
    /nutzt.{0,100}cookies/gi,
    /sie.{0,100}können.{0,100}ihre.{0,100}auswahl/gi,
    /und.{0,100}ähnliche.{0,100}technologien/gi,
    /cookies.{0,100}wir.{0,100}verwenden/gi,
    /(?:nur|nicht).{0,100}(?:zusätzliche|essenzielle|funktionale|notwendige|erforderliche).{0,100}(?:cookies|akzeptieren|erlauben|ablehnen)/gi,
    /weiter.{0,100}(?:ohne|mit).{0,100}(?:einwilligung|zustimmung|cookies)/gi,
    /(?:cookies|einwilligung).{0,100}ablehnen/gi,
    /nur funktionale cookies akzeptieren/gi,
    /optionale ablehnen/gi,
    /zustimmung verweigern/gi,
    /\bspeichern und\/oder (?:zugreifen|abrufen)\b/gi,
    /\bunsere partner bitten um ihre zustimmung\b/gi,
    DE_COOKIE_VERB,
    /\b(?:werden|wird) (?:\S+ ){0,3}cookies (?:verwendet|eingesetzt|gesetzt|genutzt)\b/gi,
    /\bcookies? zum einsatz\b|\beinsatz von cookies\b/gi,
    /\beinverstanden\b.{0,60}\bcookies\b|\bcookies\b.{0,80}\beinverstanden\b/gi,
    /\b(?:alle|alles) (?:cookies|optionalen \S+) (?:akzeptieren|zulassen|erlauben|zustimmen)\b/gi,
    /\bzustimmen und weiter\b|\bweiter,? ohne zu (?:akzeptieren|zustimmen)\b/gi,
    /\b(?:einwilligung|zustimmung) (?:zu|zur|in die) (?:\S+ )?cookies\b|\bcookie-(?:zustimmung|einwilligung)\b/gi,
    /\btracking-technologien\b/gi,
    DE_SITE_USES_COOKIES,
    // verb before the subject: "Für die Analyse nutzen wir Cookies"
    /\b(?:verwenden|nutzen|benutzen|setzen) wir\b.{0,100}cookies/gi,
    /\bwir\b.{0,100}\bsetzen\b.{0,100}cookies/gi,
    /\bbenutz(?:t|en)\b.{0,100}cookies/gi,
    /\bdurch die (?:weitere )?nutzung (?:unserer|dieser) (?:webseite|website|seite)\b.{0,100}datenschutz/gi,
    /\bakzeptier\w* (?:du |sie )?(?:die )?verwendung (?:\S+ )?cookies\b/gi,
    /\bmit werbetracking weiterlesen\b|\bweiter mit werbung\b|\bcon tracking e annunci\b/gi,
    // in page text, a footer line such as "Diese Website verwendet Cookies. Mehr erfahren" needs a consent control nearby (see heuristic-negatives.ts)
    DE_THIS_SITE_COOKIES,
    /(?:durch die weitere nutzung.{0,100}cookie)|(?:cookie.{0,100}durch die weitere nutzung)/gi,
    /\b(?:analyse|statistik)-?cookies\b/gi,
    /\b(?:marketing|tracking)-?cookies\b/gi,
    /\bcookies oder (?:andere|ähnliche)/gi,
    // "Wenn Sie auf „Alle akzeptieren“ klicken, stimmen Sie …", "Durch Klicken auf „Alle akzeptieren“ gestatten Sie …"
    /\b(?:indem sie auf|wenn sie auf|durch (?:das )?klicken auf)\b.{0,80}?\b(?:stimmen sie|gestatten sie|willigen sie|erklären sie sich)\b/gi,
    /\bbenötigen wir (?:ihre|deine) (?:einwilligung|zustimmung)\b/gi,
    {
      pattern: /\b(?:einwilligung|zustimmung)\b.{0,60}\b(?:jederzeit|widerrufen)\b|\bmit (?:ihrer|deiner) (?:einwilligung|zustimmung)\b/gi,
      input: "popup"
    },
    /\bwelche cookies sie (?:zulassen|akzeptieren)\b/gi,
    /\bcookies?\b.{0,60}\bauf (?:ihrem|deinem) (?:gerät|endgerät)\b/gi,
    /\bin form von cookies\b|\bblockierung bestimmter arten von cookies\b/gi,
    /\b(?:notwendige|essenzielle|funktionale) cookies\b/gi,
    // innerText can put every word on its own line
    /\bwir\s+(?:verwenden|nutzen|setzen)\s+cookies\b/gi,
    /\bzwecken und anbietern\b/gi,
    /\bweiter ohne akzeptanz\b/gi,
    // NL
    GEBRUIK_VAN_COOKIES,
    /(?:we|wij).{0,100}gebruiken.{0,100}cookies.{0,100}om/gi,
    /cookies.{0,100}en.{0,100}vergelijkbare/gi,
    /cookies.{0,100}(?:afwijzen|weigeren|verwerpen)/gi,
    /alleen.{0,100}noodzakelijke?\b/gi,
    /cookies weigeren/gi,
    /weiger.{0,100}cookies/gi,
    /doorgaan zonder (?:te accepteren|akkoord te gaan)/gi,
    /alleen.{0,100}(?:optionele|functionele|functioneel|noodzakelijke|essentiële|standaard).{0,100}cookies/gi,
    /\b(?:op te slaan en\/of te (?:raadplegen|openen|lezen)|opslaan en\/of (?:openen|raadplegen|lezen)|slaan informatie\b.{0,60}\bop en\/of)\b/gi,
    /\bonze partners vragen om (?:jouw|uw|je) toestemming\b/gi,
    /\bwij en onze (?:\d+ )?partners\b/gi,
    /\b(?:gebruiken|gebruikt|plaatsen|plaatst)\b(?: \S+){0,3} cookies\b/gi,
    /\baccepteer alle cookies\b/gi,
    // Dutch words only: "tracking cookies" and "marketing cookies" are also English prose and footer links
    /\b(?:analytische|functionele|essentiële|noodzakelijke) cookies\b/gi,
    /(?:te blijven gebruiken.{0,100}cookie)|(?:cookie.{0,100}te blijven gebruiken)/gi,
    /cookies.{0,100}beste? (?:mogelijke )?(?:ervaring|gebruikerservaring)/gi,
    /\b(?:we|wij) (?:gebruiken|plaatsen)\b.{0,100}cookies/gi,
    /\bgebruiken (?:we|wij) cookies\b/gi,
    /\bplaatsen van\b.{0,50}cookies/gi,
    /\bte blijven gebruiken\b.{0,100}privacy/gi,
    /\bdoor op\b.{0,60}?\bte klikken\b.{0,40}?\bga(?:at)? (?:u|je) akkoord\b/gi,
    /\balle cookies accepteren\b/gi,
    /\btoestemming voor (?:\S+ ){0,3}cookies\b/gi,
    // Spanish (ES)
    /(si|al) contin[úu]a[sr]?( navegando)?.{0,100} cookie/gi,
    /(usamos|utilizar?|utilizamos)( (tanto|las))?.{0,20}cookie/gi,
    /\b(hacemos|hace) uso de cookies\b/gi,
    /\busa cookies de google\b/gi,
    /acepta.{0,80} uso de cookies/gi,
    /al utilizar nuestro sitio web.{0,80}cookie/gi,
    /almacenar la información en un dispositivo y\/?o acceder a ella/gi,
    /cookie.{0,30} utiliza/gi,
    /cookies propias y de/gi,
    /cookies.{0,80}son necesarias/gi,
    /est[ea] (sitio|página|web)( web)?( también)? (usa|utiliza|requiere del uso de|se sirven|emplea) cookies?/gi,
    /navegando.{0,100}cookie/gi,
    /nosotros y nuestros( \d+)? (socios|proveedores).{0,180} cookies/gi,
    /recopilamos y almacenamos datos de usted y de su dispositivo/gi,
    /utilizamos tecnolog[ií]as como las cookies/gi,
    /\b(?:almacenar|almacenamos) y\/o (?:acceder|accedemos)\b/gi,
    /\bnuestros socios solicitan su consentimiento\b/gi,
    /\b(?:tanto nosotros como|nosotros y) nuestros (?:\d+ )?socios\b/gi,
    /\bcontinuar sin aceptar\b|\bsolo las necesarias\b/gi,
    /\bacept\w* (?:\S+ ){0,3}uso de (?:las )?cookies\b/gi,
    /\bcookies (?:técnicas|analíticas|propias|de terceros|opcionales|necesarias)\b/gi,
    /\blas cookies nos (?:ayudan|permiten)\b/gi,
    /\b(?:instalamos|empleamos)\b(?: \S+){0,4} cookies\b/gi,
    /\bacept(?:a|ar|as)? (?:el uso de |las )?(?:\S+ )?cookies\b|\bnecesitamos usar cookies\b/gi,
    /\bal hacer clic en\b.{0,80}?\bcookies\b/gi,
    /\b(?:aceptar|rechazar) todas las cookies\b/gi,
    /\bestrictamente necesarias\b/gi,
    /\balmacenar o acceder a (?:la )?información\b/gi,
    /\btecnolog[ií]as de seguimiento\b/gi,
    // Polish (PL)
    // examples:
    //  wykorzystuje pliki cookie (uses cookies)
    //  Wykorzystujemy informacje w plikach cookie (We use information in cookies)
    /(używamy|stosujemy|stosuje|wykorzystujemy|wykorzyst(uje|ywane))( są)?.{0,20} plik(i|ów|ach) [„"]?cookie/gi,
    /(używać|używamy).{0,80} (ciasteczek|cookie)/gi,
    /cele przetwarzania twoich danych przez zaufanych partnerów iab/gi,
    /dzięki (plikom cookie|ciasteczkom|cookie)/gi,
    /korzysta.{0,80} plików cookie/gi,
    /korzystamy z technologii, takich jak pliki cookie/gi,
    /korzystamy.{0,50} cookies/gi,
    /niektóre pliki cookies/gi,
    /pliki cookies i pokrewne im technologie umożliwiają poprawne działanie strony i pomagają nam dostosować ofertę do twoich potrzeb/gi,
    /przechowywanie informacji na urządzeniu lub dostęp do nich/gi,
    /przechowywanie plików cookie na swoim urządzeniu/gi,
    /przechowywać i uzyskiwać dostęp do informacji na twoich urządzeniach/gi,
    /przetwarzamy.{0,80} cookie/gi,
    /strona.{0,50} używa (ciasteczek|cookie)/gi,
    /ta strona korzysta z ciasteczek/gi,
    /uzyskujemy dostęp i przechowujemy informacje na urządzeniu/gi,
    /używa plik[ió]w? cookie/gi,
    /używamy plików.{0,20}cookie/gi,
    /wykorzystują .{0,100}cookie/gi,
    /za pomocą plików cookies.{0,100} my lub nasi partnerzy/gi,
    /zgodą my i nasi partnerzy możemy wykorzystywać precyzyjne dane geolokalizacyjne i identyfikację/gi,
    // Catalan (CA)
    /cookies pròpies i de tercers/gi,
    /utilitzem galetes/gi,
    /únicament utilitza galetes pròpies amb finalitat tècnica\b/gi,
    /este lloc web utilitza només cookies tècniques necessàries per al seu funcionament/gi,
    /utilitza cookies tècniques,\s*de personalització i anàlisi/gi,
    /utilitzem cookies i altres tecnologies/gi,
    /\b(?:utilitz\w*|fa servir|fem servir|usem)\b(?: \S+){0,3} (?:cookies|galetes)\b/gi,
    // Basque (EU)
    /cookie propio eta hirugarrenenak helburu teknikoarekin erabiltzen ditu/gi,
    /cookie propioak eta hirugarrenen cookieak erabiltzen ditugu/gi,
    /cookie propioak eta hirugarrenenak helburu teknikoarekin erabiltzen ditu/gi,
    /cookie[-\s]*ak erabiltzen ditu/gi,
    /cookieak erabiltzen ditu/gi,
    /guk eta gure \d+ bazkideek cookieak eta identifikadoreak erabiltzen ditugu/gi,
    /norberaren eta hirugarrenen cookie-?ak baino ez ditu erabiltzen/gi,
    /web orri honek cookieak erabiltzen ditu/gi,
    /webgune honek cookie propioak eta hirugarrenen cookie-fitxategiak erabiltzen ditu/gi,
    // Galician (GL)
    /^\s*empregamos cookies propias\b/gi,
    /este portal emprega cookies propias ou de terceiros con fins analíticos/gi,
    // Russian (RU)
    // e.g. "мы используем файлы cookie", "сайт использует куки", "используются технологии cookie"
    // note: \w does not match Cyrillic, so these use explicit character ranges
    /использу[а-яё]*.{0,40}(?:файл[а-яё]*[\s-]+)?(?:cookie|куки)/gi,
    /(?:cookie|куки).{0,40}использу[а-яё]*/gi,
    /(?:использовани[а-яё]*|обраб(?:отк|атыва)[а-яё]*|хранени[а-яё]*).{0,20}(?:файл(?:ов|ы)[\s-]+)?(?:cookie|куки)/gi,
    /технологи[а-яё]*\s+(?:cookie|куки)/gi,
    // e.g. "сайт собирает cookie", "мы применяем файлы cookie", "сохраняем куки на вашем устройстве"
    /(?:собира[а-яё]*|сбор|применя[а-яё]*|сохраня[а-яё]*|размеща[а-яё]*|устанавлива[а-яё]*).{0,30}(?:файл[а-яё]*[\s-]+)?(?:cookie|куки)/gi,
    // "файлы cookie" / "cookie-файлы" / "куки-файлы" in any phrasing
    /(?:файл[а-яё]*[\s-]+(?:cookie|куки)|(?:cookie|куки)[\s-]+файл[а-яё]*)/gi,
    // cookies described without the word: "файлов, сохраняемых в браузере пользователя"
    /файл[а-яё]*,?\s+(?:сохраня[а-яё]*|хран[а-яё]*)[а-яё\s]{0,30}браузер/gi,
    // Italian (IT)
    // e.g. "usiamo i cookie", "utilizziamo cookie tecnici", "questo sito utilizza i cookie", "noi e i nostri partner utilizziamo i cookie"
    /(?:usiamo|utilizziamo).{0,20}cookie/gi,
    /sito.{0,50}(?:usa|utilizza).{0,20}cookie/gi,
    /noi e i nostri.{0,20}partner.{0,100}cookie/gi,
    /\b(?:utilizziamo|usiamo|impieghiamo|installiamo)\b(?: \S+){0,3} cookies?\b/gi,
    /\b(?:utilizza|utilizzano|usa|usano|impiega|installa|fa uso di)\b(?: \S+){0,3} cookies?\b/gi,
    /\bcookies? (?:tecnici|di profilazione|di terze parti|analitici|statistici|di marketing)\b/gi,
    /\b(?:acconsent|accett)\w*\b.{0,40}\b(?:uso|utilizzo|installazione)\b.{0,15}\bcookies?\b/gi,
    /\b(?:continuando|proseguendo)(?: la| nella)? navigazione\b.{0,80}\b(?:accett|acconsent)\w*/gi,
    /\b(?:continua|prosegui|chiudi) senza accettare\b/gi,
    /\brifiuta e abbonati\b/gi,
    /\bconsenso (?:all.(?:uso|utilizzo) (?:dei |di )?)?cookies?\b/gi,
    /\b(?:insieme ai|con i) nostri (?:\d+ )?partner\b/gi,
    /\bterze parti selezionate\b/gi,
    /\b(?:archiviare|archiviamo|memorizzare|memorizziamo) e\/o (?:accedere|accediamo)\b/gi,
    USO_DEI_COOKIE,
    /\butilizz\w*\b.{0,30}cookie/gi,
    /\b(?:questo|il nostro) sito\b.{0,100}cookie/gi,
    /\bcookie\b.{0,30}\btecnologie (?:simili|analoghe)\b/gi,
    /\bcliccando su\b.{0,80}?\bcookie/gi,
    /\b(?:accetta|rifiuta) tutti i cookie/gi,
    // TCF: "noi e i nostri partner archiviamo …", "… potremmo utilizzare dati di localizzazione", not "partner commerciali"
    /\bnoi e i nostri (?:\d+ )?partner (?:archivia\w*|memorizz\w*|potremmo|trattiamo)\b/gi,
    /\bcookies? (?:essenziali|necessari)\b/gi,
    // Swedish (SV)
    // e.g. "vi använder cookies", "vi använder spårningstekniker såsom cookies", "webbplatsen använder kakor"
    /(?:vi|webbplatsen|webbplats|sajten|sidan)\s+använder.{0,60}(?:cookies|kakor)/gi,
    // any subject and inverted order: "Svenska kraftnät använder kakor", "använder vi också cookies", "vill använda cookies",
    // "vi sätter inga egna cookies"
    /\b(?:använd(?:er|a)|sätter|nyttjar) (?:vi |sig av |oss av )?(?:\S+ ){0,3}(?:cookies|kakor)\b/gi,
    // passive: "på webbplatsen används kakor", "kakor används för att …"
    /\banvänds (?:\S+ ){0,2}(?:cookies|kakor)\b|\b(?:cookies|kakor)\b.{0,60}\banvänds\b/gi,
    ANVANDNING_AV_COOKIES,
    /\b(?:godkänn|accepter|tillåt)\S* (?:\S+ ){0,4}(?:cookies|kakor)\b|\b(?:cookies|kakor) (?:som )?du tillåter\b/gi,
    // a button or "… nödvändiga kakor", not "endast nödvändiga resurser"
    /\b(?:endast|bara|enbart) nödvändiga(?: (?:cookies|kakor))?(?![ \t]*[\wåäö])/gi,
    // TCF wording
    /\blagra och\/eller (?:få åtkomst till|komma åt) information\b/gi,
    /\b(?:dess|våra) partners?\b.{0,100}\b(?:cookies|kakor)\b/gi,
    /\btekniker (?:såsom|som) (?:cookies|kakor)\b/gi,
    // Japanese (JA)
    // e.g. "当サイトはCookieを使用しています", "クッキー（Cookie）を利用しています"
    /(?:cookie|クッキー).{0,20}を(?:使用|利用)/gi,
    // e.g. "閲覧履歴を外部サービスに送信"
    /(?:閲覧履歴|端末情報|利用者情報).{0,30}を外部(?:サービス|事業者|に|へ)/gi,
    // Danish (DA)
    // e.g. "vi bruger cookies", "hjemmesiden bruger cookies til at ..."
    /\b(?:bruger|anvender|benytter) cookies\b/gi,
    // Norwegian (NO)
    // e.g. "vi bruker informasjonskapsler", "kan vi bruke valgfrie informasjonskapsler", "nettstedet bruker cookies"
    /\b(?:vi|nettstedet|nettsiden|siden)\s+bruker?\s.{0,60}?(?:informasjonskapsler|cookies)/gi,
    /\bvi benytter(?: \S+)? (?:cookies|informasjonskapsler)\b/gi,
    /\bbruk av (?:cookies|informasjonskapsler)\b/gi
  ];
  var REJECT_PATTERNS_ENGLISH = [
    // e.g. "reject", "reject all", "reject all cookies", "reject cookie", "deny all", "refuse cookies", "decline", "disallow cookies",
    // "reject non-essential cookies", "reject unnecessary cookies", "reject all but necessary", "reject all and close"
    // note that "reject and subscribe" and "reject and pay" are excluded via BUTTON_NEVER_MATCH_PATTERNS
    /^\s*(no,?\s*)?(i\s+)?(reject|deny|refuse|decline|disable|disallow)\s*(all)?\s*(but|except)?\s*(non[- ]?essential|un(necessary|required)|optional|additional|targeting|analytics|marketing|non[- ]?necessary|extra|tracking|advertising|necessary|essential)?\s*(cookies?)?\s*(and\s+close)?\s*$/is,
    // e.g. "i do not accept", "do not accept cookies", "i do not accept the use of cookies", "do not allow cookies", "dont allow"
    /^\s*(no,?\s*)?(i\s+)?(do\s+not|dont)\s+(accept|allow)\s*(the\s+use\s+of\s+)?(any\s+)?(cookies)?\s*$/is,
    // e.g. "continue without accepting", "continue without agreeing", "continue without agreeing →"
    /^\s*(continue|proceed|continue\s+browsing)\s+without\s+(accepting|agreeing|consent|cookies|tracking)(\s*→)?\s*$/is,
    // essential/necessary/functional-only, e.g. "essential cookies only", "accept only essential cookies",
    // "allow necessary cookies continue", "use essential cookies only", "functional only", "essential only cookies", "i confirm necessary",
    // "proceed with necessary cookies only"
    /^\s*(i\s+)?(want\s+to\s+)?(only\s+)?(use|accept|allow|keep|enable|choose|continue\s+with|proceed\s+with|i\s+confirm)\s*(only\s+)?(strictly\s+)?(necessary|essential|essentials|functional|required|minimal)\s*(cookies)?\s*(continue|only)?\s*$/is,
    /^\s*(i\s+)?(want\s+to\s+)?only\s+(strictly\s+)?(necessary|essential|essentials|functional|required|minimal)\s*(cookies)?\s*(continue|only)?\s*$/is,
    /^\s*(strictly\s+)?(necessary|essential|essentials|functional|required|minimal)\s+((cookies\s+)?only|only\s+cookies)\s*$/is,
    // e.g. "do not sell or share my personal information", "do not share my personal information", "opt out of sale ..." (CCPA)
    // "do not sell page" is a link; "do not sellcookie settings" is two concatenated buttons
    /do\s+not\s+sell(?!\s*(page|cookie settings))|do\s+not\s+share\s+my\s+(personal\s+)?(information|info|data)|opt\s+out\s+of\s+sale/is,
    // e.g. "opt-out of sale/share or targeted advertising", "opt-out of advertising/social media cookies"
    /^opt[ -]?out of /is,
    // e.g. "reject all except strictly necessary", "reject all (except necessary cookies)"
    /except\s+(strictly\s+)?necessary/is,
    // e.g. "disagree", "i disagree", "disagree and close"
    /^(i\s+)?disagree\s*(and\s+close)?$/i,
    "no",
    /^no,? thank(s| you)$/is,
    // e.g. "no cookies", "no cookies for me, thanks", "rather not", "no, rather not"
    /^no,?\s+cookies(\s+for\s+me)?(,?\s*thank(s| you))?$/is,
    /^(no,?\s+)?rather not$/is,
    /^opt[ -]out$/is,
    "dont enable",
    "i do not agree"
  ];
  var REJECT_PATTERNS_DUTCH = [
    // weigeren / afwijzen / verwerpen (reject verbs, any position)
    /weiger|afwijz|verwerp/is,
    // "wijs (alles/ze) af" (reject verb with split particle)
    /wijs\b.*\baf\b/is,
    // "alleen/enkel/uitsluitend ... (noodzakelijk|functioneel|essentieel|...)"
    /(^|\s)(alleen|enkel|uitsluitend)\s+.{0,20}(noodzakelijk|functione|essenti|vereiste|verplichte|strikt|minimale|basis|basic|standaard)/is,
    // essential/necessary-only nouns
    /^\s*(accepteer\s+|aanvaard\s+|gebruik\s+|sta\s+|ik wil\s+)?(alleen\s+|enkel\s+|uitsluitend\s+|strikt\s+)?(de\s+)?(noodzakelijke?|functionele?|functioneel|essentiële|essentieel|vereiste|verplichte|minimale|basiscookies|basis|standaard)\s*(cookies?)?\s*(accepteren|toestaan|aanvaarden)?\s*$/is,
    // continue without accepting / consent
    /(doorgaan|ga door|ga verder|verder)\s+.{0,15}(zonder|aanvaard)/is,
    // "nee" refusals (but not "nee, sluiten" → acknowledge)
    /^nee(,?\s+(bedankt|dank je|dankje|liever niet|liever geen cookies|geen persoonlijke cookies|geen cookies.*|weigeren?))?$/is,
    "niet accepteren",
    "niet akkoord",
    "ik ga niet akkoord",
    "liever niet",
    "geen cookies toestaan",
    "liever geen cookies",
    "functioneel altijd actief",
    // e.g. "ik accepteer geen cookies", "nee, ik wil geen optimale cookies"
    /^(nee,?\s+)?(ik\s+)?(wil|accepteer|aanvaard)\s+geen\s+(\S+\s+)?cookies$/is
  ];
  var REJECT_PATTERNS_FRENCH = [
    // refuser / rejeter / interdire / décliner (reject verbs, any position)
    // "refuser et s'abonner" / "refuser et payer" are excluded via BUTTON_NEVER_MATCH_PATTERNS
    // skip English prose such as "cookies that you can refuse"
    /^(?!.*\bcan refuse\b)(.*\s)?(refus|rejet|rejeter|interdire|interdis|déclin|declin)/is,
    // only necessary / essential / technical / functional
    /^(?=.*(cookie|nécessaire|essentiel|techni|requis|obligatoire|fonctionnel|indispensable|sdk)).*(uniquement|seulement|indispensable|strictement nécessaire|que les cookies\s+(nécessaires|techniques|essentiels|indispensables|fonctionnels))/is,
    // continue/proceed without accepting; refuse everything; disable purposes
    /(sans accepter|ne pas accepter|je naccepte rien|je désactive)/is,
    // "non" / "non, merci"
    /^non(,?\s+merci\.?)?$/is
  ];
  var REJECT_PATTERNS_GERMAN = [
    // "... ablehnen" / "ablehnen ..." (reject/decline). Exclude the settings-list phrase "einstell(ungen|en) oder ablehnen".
    /^(?!einstell(ungen|en) oder ablehnen$).*ablehnen/is,
    // verweigern / verweigere / verweigert (refuse)
    /verweiger/is,
    // essential/necessary/functional-only variants (accepting only necessary → reject)
    /^\s*(nur|ausschließlich|lediglich|weiter\s+mit|mit|akzeptiere?n?|unbedingt|es\s+werden\s+nur)?\s*(technisch\s+)?(notwendige?[nrs]?|essenzielle?[nrs]?|essentielle?[nrs]?|erforderliche?[nrs]?|funktionale?[nrs]?|funktionelle?[nrs]?|wesentliche?[nrs]?)\s*(cookies?|technologien|funktionscookies|dienste)?\s*(akzeptieren|erlauben|zulassen|verwenden|annehmen|setzen|speichern|zustimmen|auswählen)?\.?\s*$/is,
    // continue with only necessary/functional cookies
    /^(weiter\s+|nur\s+)?mit\s+(nur\s+|ausschließlich\s+|lediglich\s+)?(den\s+)?(technisch\s+)?(notwendigen|essenziellen|essentiellen|erforderlichen|funktionalen|funktionellen)\s+(cookies\s+)?fortfahren\.?$/is,
    // continue without consent
    /(^|\s)(ohne\s+(zu\s+)?(einwilligung|zustimmung|einverständnis|annahme|annehmen|akzeptanz|akzeptieren)|(weiter|fortfahren)\s+ohne)/is,
    // negations / refusals not covered by the regexes above
    "nein, danke",
    "nein, bitte nicht",
    "nein, ich stimme nicht zu",
    "nicht zustimmen",
    "nicht einverstanden",
    "ich lehne ab",
    "mit erforderlichen einstellungen fortfahren"
  ];
  var REJECT_PATTERNS_ITALIAN = [
    // rifiuta / rifiutare / rifiuto / nega / negare / blocca (reject verbs)
    /(^|\s)(rifiut|neg(a|are|hi)|blocca i cookie)/is,
    // accept/use only necessary / essential / technical
    /^\s*(accetta|accettare|usa|installa|consenti|chiudi e prosegui( solo con)?)?\s*(solo|soltanto|unicamente)?\s*(i\s+|gli\s+)?(cookies?\s+)?(strettamente\s+)?(necessari|necessary|essenziali|tecnici|di navigazione)\s*(necessari|tecnici|essenziali)?\s*$/is,
    // continue without accepting
    /continua(re)? senza accettare/is,
    "non accetto"
  ];
  var REJECT_PATTERNS_BRAZILIAN_PORTUGUESE = [
    // (deny)
    /^\s*(rejeitar|recusar|desativar|bloquear|negar|não\s*aceito|não \s*aceitar)\s*$/is,
    // (proceed) (without accepting)
    /^\s*(continuar|prosseguir|seguir)\s*(sem\s*aceitar)\s*$/is,
    // (deny) (everything) (optional)
    /^\s*(rejeitar|recusar|desativar|bloquear|negar|não\s*aceito|não \s*aceitar)\s*(tudo|o)?\s*(opcional|(não[-\s](essencial|funcional|obrigatório|necessário)))?\s*$/is,
    // (deny) (all) (the) (optional) (cookies)
    /^\s*(rejeitar|recusar|desativar|bloquear|negar|não\s*aceito|não \s*aceitar)\s*(todos)?\s*(os)?\s*(cookies)?\s*(opcionais|(não[-\s](essenciais|funcionais|obrigatórios|necessários)))?\s*$/is,
    // (accept) (only) (the) (essential)
    /^\s*(aceitar|utilizar)?\s*(apenas|somente|só)?\s*(o)?\s*(essencial|funcional|obrigatório|necessário)\s*$/is,
    // (accept) (only) (the) (essential) (cookies)
    /^\s*(aceitar|utilizar)?\s*(apenas|somente|só)?\s*(os)?\s*(cookies)?\s*(essenciais|funcionais|obrigatórios|necessários)\s*$/is
  ];
  var REJECT_PATTERNS_SPANISH = [
    // rechazar / denegar / declinar / negar (reject verbs, any position)
    // "rechazar y pagar" / "rechazar y suscribirse" are excluded via BUTTON_NEVER_MATCH_PATTERNS
    /(^|\s)(rechaz|recház|deneg|negar|declin)/is,
    // accept/allow/use (only) necessary / essential / technical / functional / own
    /^\s*(aceptar?|acepta|permitir|permite|usar|utilizar)?\s*(solo|sólo|només|únicamente)?\s*(las?\s+|los\s+)?(cookies?\s+)?(estrictamente\s+)?(necesari\w*|esencial\w*|imprescindibl\w*|técnic\w*|obligatori\w*|funcional\w*|propias)\s*$/is,
    // "solo/sólo/no, sólo ... necessary/essential"
    /^(no,?\s+)?(solo|sólo|només)\s+(usar\s+|las?\s+|los\s+|lo\s+)?.{0,20}(necesari|esencial|estrictamente)/is,
    // refusals / opt-outs
    /^(no acept|no consentir|no permitir|no estoy de acuerdo|no,? gracias|sin consentimiento|continuar sin aceptar|prefiero rechazarlas|descartar todas)/is,
    "acceptar nom\xE9s les necess\xE0ries",
    "nom\xE9s sutilitzen cookies quan \xE9s necessari",
    "pulsa aqu\xED para desactivar las cookies opcionales"
  ];
  var REJECT_PATTERNS_SWEDISH = [
    // avvisa / avböj / neka / förneka (reject verbs)
    /(^|\s)(avvisa|avböj|neka|nekar|förneka)/is,
    // (allow/accept/use) only necessary cookies/kakor
    /(bara|endast|enbart)\s+nödvändig/is,
    // "godkänn/acceptera/använd/tillåt (bara/endast/enbart) nödvändiga (cookies/kakor)"
    /^(ok,?\s+|nej,?\s+)?(jag\s+)?(godkänn\w*|godta|acceptera\w*|använd\w*|tillåt|spara)?\s*(bara|endast|enbart)?\s*(strikt\s+)?nödvändiga?t?( (cookies|kakor|tjänster))?\.?$/is,
    // continue without accepting
    /fortsätt utan att (acceptera|godkänna)/is,
    /strikt nödvändig/is,
    "till\xE5t inte cookies",
    "jag accepterar endast grundl\xE4ggande kakor"
  ];
  var REJECT_PATTERNS_DANISH = [
    // afvis / afvis alle / afvis alle cookies (reject verbs)
    /(^|\s)afvis/is,
    // (accept/allow) only necessary cookies
    /^(accepter\s+|tillad\s+)?(kun|udelukkende)\s+(strengt\s+)?nødvendige( cookies)?$/is,
    // "nej tak" (no thanks), e.g. "du kan sige nej tak til statistik"
    /^nej(,?\s+tak)?$/is,
    /^(du kan )?(sige )?nej,? tak til \S+$/is
  ];
  var REJECT_PATTERNS_NORWEGIAN = [
    // avvis / avslå (reject verbs), not the status "avslått" (rejected)
    /(^|\s)(avvis|avslå)(\s|$)/is,
    // (accept/allow/use) only necessary cookies
    /^(godta\s+|tillat\s+|aksepter\s+|bruk\s+)?(kun|bare)\s+(strengt\s+)?nødvendige( (informasjonskapsler|cookies))?$/is,
    // "nei" / "nei takk" (no thanks)
    /^nei(,?\s+takk)?$/is
  ];
  var REJECT_PATTERNS_CATALAN = [
    /(^|\s)rebutj/is,
    "no accepto",
    "no, gr\xE0cies",
    // accept/allow/use (only) necessary / essential / technical / functional
    /^\s*(acceptar?|accepto|permetre|utilitzar|usar)?\s*(només|sols|únicament)?\s*(les\s+|els\s+)?(galetes\s+|cookies?\s+)?(estrictament\s+)?(necess[aà]ri\w*|essencial\w*|tècni\w*|funcional\w*|imprescindibles)\s*$/is,
    // continue without accepting
    /^continuar sense acceptar/is
  ];
  var REJECT_PATTERNS_GALICIAN = [/(^|\s)rexeitar/is];
  var REJECT_PATTERNS_BASQUE = [/(^|\s)(baztertu|ukatu)/is];
  var REJECT_PATTERNS_PORTUGUESE = [/^aceitar apenas cookies essenciais\.$/];
  var REJECT_PATTERNS_CZECH = ["povolit pouze nezbytn\xE9 cookie"];
  var REJECT_PATTERNS_POLISH = [
    // odrzuć / odrzucam / odmawiam / rezygnuję / blokuj wszystkie (reject verbs)
    /odrzu(ć|cam|cenie|cać|canie|cić)|odmaw|odmowa|odmów|rezygnuj|blokuj wszystk/is,
    // (accept) only necessary / required
    /(^|\s)tylko\s+(bezwzględnie\s+)?(niezbędn\w*|wymagan\w*|konieczne)/is,
    /(akceptuj|akceptuję|zaakceptuj|zatwierdź|potwierdzam|zezwól)\s+(tylko\s+)?(na\s+)?(niezbędn\w*|wymagan\w*|konieczne)/is,
    /korzystaj wyłącznie z niezbędn/is,
    // continue without accepting / consent
    /kontynuuj bez (akceptacj|akceptowani|wyrażania zgody)/is,
    // refusals
    /nie (akceptuję|zgadzam|wyrażam zgody|wyrażaj zgody|zezwalaj|potwierdzam)/is,
    /^nie(,?\s+(dziękuję|nie zgadzam.*))?$/is,
    "niezb\u0119dne",
    "niezb\u0119dne pliki cookie",
    /^funkcjonalne pliki cookie \(wymagane\)$/
  ];
  var REJECT_PATTERNS_RUSSIAN = [
    // отклонить / отказаться / запретить (reject verbs); \w does not match Cyrillic
    /(^|\s)(отклон[а-яё]*|отказ[а-яё]*|откаж[а-яё]*|запрет[а-яё]*|запрещ[а-яё]*)/is,
    // "только необходимые (файлы cookie)" / "принять только необходимые куки"
    /^\s*(принять\s+|принима[а-яё]+\s+|разрешить\s+|использовать\s+|оставить\s+)?(только|лишь)\s+(строго\s+)?(необходим[а-яё]+|нужн[а-яё]+|обязательн[а-яё]+|техническ[а-яё]+|функциональн[а-яё]+)(\s+файл[а-яё]*)?([\s-]+(cookie|куки)([\s-]+файл[а-яё]*)?)?\s*$/is,
    // refusals: "не принимаю", "не согласен", "не соглашаюсь", "нет, спасибо"
    /^\s*(не\s+(принима[а-яё]+|соглас[а-яё]+|разреша[а-яё]+|хочу)|нет(,?\s+спасибо)?)\s*$/is
  ];
  var REJECT_PATTERNS_TURKISH = ["reddet", "\xE7erezleri reddet"];
  var REJECT_PATTERNS_INDONESIAN = ["tolak cookie"];
  var REJECT_PATTERNS_JAPANESE = [
    // e.g. "拒否", "すべて拒否", "全て拒否する", "cookieを拒否"
    /^(すべて|全て)?\s?(の)?(cookie|クッキー)?\s?(を)?拒否(する)?$/i,
    "\u540C\u610F\u3057\u306A\u3044",
    "\u540C\u610F\u3057\u307E\u305B\u3093"
  ];
  var REJECT_PATTERNS = [
    ...REJECT_PATTERNS_ENGLISH,
    ...REJECT_PATTERNS_DUTCH,
    ...REJECT_PATTERNS_FRENCH,
    ...REJECT_PATTERNS_GERMAN,
    ...REJECT_PATTERNS_ITALIAN,
    ...REJECT_PATTERNS_BRAZILIAN_PORTUGUESE,
    ...REJECT_PATTERNS_SPANISH,
    ...REJECT_PATTERNS_SWEDISH,
    ...REJECT_PATTERNS_DANISH,
    ...REJECT_PATTERNS_NORWEGIAN,
    ...REJECT_PATTERNS_CATALAN,
    ...REJECT_PATTERNS_GALICIAN,
    ...REJECT_PATTERNS_BASQUE,
    ...REJECT_PATTERNS_PORTUGUESE,
    ...REJECT_PATTERNS_CZECH,
    ...REJECT_PATTERNS_POLISH,
    ...REJECT_PATTERNS_RUSSIAN,
    ...REJECT_PATTERNS_TURKISH,
    ...REJECT_PATTERNS_INDONESIAN,
    ...REJECT_PATTERNS_JAPANESE
  ];
  var BUTTON_NEVER_MATCH_PATTERNS = [
    // text of several concatenated buttons, or popup body text rather than a button
    /accept all.*reject all|reject all.*accept all/is,
    /^.{300,}$/s,
    /pay|subscribe/is,
    /abonneer/is,
    /abonnier/is,
    /abonner/is,
    /abbonati/is,
    /iscriviti/is,
    /abbonare/is,
    /iscrivere/is,
    /sostienici/is,
    /suscribir/is,
    // Spanish (ES)
    /^abandonar este sitio$/,
    /suscribo/,
    /^accede gratis con cookies publicitarias$/,
    /pagar/,
    /suscríbete/,
    /sin cookies .{0,10}euro/s,
    // Polish (PL)
    /subskrybuj|subskrypcj/,
    // Russian (RU): paywall/subscription wording, e.g. "отказаться от подписки", "оплатить"
    /подписатьс|подписк|оплатит|оплачива/is
  ];
  var SETTINGS_PATTERNS = [
    // Multilingual "open customization" patterns: a customization verb next to a
    // cookie/preference/settings/options/details/purposes noun (both word orders).
    // The negative lookahead avoids policy links and save/confirm/accept phrases (those are accept/acknowledge/other).
    /^(?!.*\b(policy|policies|notice|statement|impressum|\w*richtlinie\w*|\w*erklärung|page|beschrijving|privacy$|beleid|politique|política|polityk|speichern|guardar|opslaan|zapisz|enregistrer|sauvegarder|bevestig|bestätig|confirm|save|submit|akzeptier|accept|zaakcept)\b)(customi[sz]e|manage|adjust|configure|personali[sz]e|let me choose|edit|change|set|select|view|see|review|update|open|show|choose|anpassen|verwalten|konfigurieren|bearbeiten|öffnen|anzeigen|einblenden|einstellen|festlegen|auswählen|wählen|aanpassen|beheren|instellen|wijzig\w*|personaliseren|personaliseer|kies|bekijk|toon|personnaliser|paramétrer|gérer|configurer|choisir|afficher|définir|modifier|configurar|personalizar|gestionar|administrar|ajustar|seleccionar|modificar|establecer|dostosuj|zarządzaj|personalizuj|ustaw\w*|zmień|pokaż|wybierz)(?!\w).{0,20}(cookies?|preferences?|settings?|options?|choices?|controls?|details?|purposes?|services?|consent|einstellung\w*|optionen|präferenzen|einzelheiten|zwecke|dienste|datenschutz\w*|auswahl|voorkeur\w*|instelling\w*|opties|diensten|préférences|paramètres|réglages|choix|détails|finalités|témoins|preferencia\w*|opciones|ajustes|configuraci\w*|detalles|servicios|elección|preferencj\w*|ustawie\w*|opcje|szczegół\w*|cele|galetes)\b/is,
    /^(?!.*\b(policy|policies|notice|statement|impressum|\w*richtlinie\w*|\w*erklärung|page|beschrijving|privacy$|beleid|politique|política|polityk|speichern|guardar|opslaan|zapisz|enregistrer|sauvegarder|bevestig|bestätig|confirm|save|submit|akzeptier|accept|zaakcept)\b)(cookies?|preferences?|settings?|options?|choices?|controls?|details?|purposes?|services?|consent|einstellung\w*|optionen|präferenzen|einzelheiten|zwecke|dienste|datenschutz\w*|auswahl|voorkeur\w*|instelling\w*|opties|diensten|préférences|paramètres|réglages|choix|détails|finalités|témoins|preferencia\w*|opciones|ajustes|configuraci\w*|detalles|servicios|elección|preferencj\w*|ustawie\w*|opcje|szczegół\w*|cele|galetes)\b(.{0,14}\W)?(customi[sz]e|manage|adjust|configure|personali[sz]e|let me choose|edit|change|set|select|view|see|review|update|open|show|choose|anpassen|verwalten|konfigurieren|bearbeiten|öffnen|anzeigen|einblenden|einstellen|festlegen|auswählen|wählen|aanpassen|beheren|instellen|wijzig\w*|personaliseren|personaliseer|kies|bekijk|toon|personnaliser|paramétrer|gérer|configurer|choisir|afficher|définir|modifier|configurar|personalizar|gestionar|administrar|ajustar|seleccionar|modificar|establecer|dostosuj|zarządzaj|personalizuj|ustaw\w*|zmień|pokaż|wybierz)(?!\w)/is,
    // settings noun + cookies, e.g. "paramètres des cookies", "ajustes de cookies", "instellingen voor cookies en diensten"
    /^(paramètres|préférences|réglages|ajustes|opciones|elección|preferencias|instellingen)( (de|des|les|voor|van))? cookies( (et des|en|y) (services|diensten|servicios))?$/is,
    "settings",
    "preferences",
    /customi(s|z)e/is,
    "more options",
    /^(?!.*\b(polic(y|ies)|notice|statement|privacy page)\b).*(manage|configure) (my|your) (preferences|choices|cookies)/is,
    /(cookie )?preference center/is,
    "configure",
    "cookie manager",
    "cookie preference",
    "let me choose",
    "cookieconsent preferences",
    /privacy choices/is,
    /^(privacy|cookie|custom) settings$/is,
    /^cookies? (settings|preferences|setting)(?!.*\bdo not\b)/is,
    /^(?!.*\b(polic(y|ies)|notice|statement|privacy page)\b).*(manage|customize|customise|opt-out|edit).*(cookies|preferences|settings|options)/is,
    "cookie consent options",
    "privacy controls",
    // German
    "einstellungen",
    // Spanish (ES)
    /^(configurar|configuración|administrar)$/,
    /^(gestionar|ver|establecer) preferencias$/,
    "ajustes",
    "centro de preferencias",
    "configura",
    /^configuración( de( las)?)? cookies?( y servicios)?$/,
    /^configurar\.\.\.$/,
    "configurarlas",
    "detalles",
    "gestiona tus preferencias",
    /^gestionar ?(las?|mis)? ?(configuración|preferencias)?(( de)? cookies?)?$/,
    "gesti\xF3n cookies",
    "gesti\xF3n de cookies",
    "mis preferencias",
    "mostrar detalles",
    "mostrar los prop\xF3sitos",
    "m\xE1s opciones",
    "no, ajustar",
    "obtener m\xE1s informaci\xF3n y configuraci\xF3n",
    "opciones de gesti\xF3n",
    "panel de configuraci\xF3n de cookies",
    "personalice",
    "personalizar",
    "preferencias de privacidad",
    "preferencias",
    "quiero configurarlas",
    "saber m\xE1s y personalizar",
    "seleccionar fines individuales",
    // Catalan (CA)
    "configura-les",
    "personalitza",
    "veure prefer\xE8ncies",
    /^(configuració|personalitzar|preferències|més opcions)$/,
    /^(configuració|preferències|opcions)( de( les)?)? (galetes|cookies?)$/is,
    /^(gestiona|gestionar|configura|configurar|personalitza|personalitzar|veure|establir|administrar)( les)?( meves)? (preferències|galetes|cookies?|opcions)$/is,
    // Galician (GL)
    "xestionar preferencias",
    // Basque (EU)
    /^(konfigurazioa|konfiguratu)$/,
    // Portuguese (PT)
    "gerenciar cookies",
    // French (FR)
    "param\xE9trage des cookies",
    "param\xE9trer",
    "personnaliser",
    "param\xE8tres",
    "pr\xE9f\xE9rences",
    "r\xE9glages",
    "d\xE9tails",
    "gestion des cookies",
    /^gérer (les |mes )?cookies$/,
    "je choisis",
    "voir les pr\xE9f\xE9rences",
    // German (DE)
    "abschnitt einzelheiten",
    "cookie-details",
    /^datenschutz-?einstellungen$/,
    "cookie-einstellungen",
    /^einstell(ungen|en) oder ablehnen$/,
    "ausw\xE4hlen",
    /^einstellungen (anpassen|ansehen|verwalten|ändern)$/,
    "erweiterte einstellungen",
    "individuelle datenschutz-pr\xE4ferenzen",
    "individuelle datenschutzeinstellungen",
    "konfigurieren",
    "mehr optionen",
    "pr\xE4ferenzen",
    "individuelle einstellungen",
    "privatsph\xE4re einstellungen",
    // Dutch (NL)
    /^(aan|an)passen$/,
    /^cookie[- ]instellingen$/,
    "cookiestatement instellingen",
    /^details (tonen|weergeven)$/,
    "instellingen",
    "meer opties",
    "zelf instellen",
    // Czech (CS)
    "podrobn\xE9 nastaven\xED",
    // Polish (PL)
    // examples:
    //  dostosuj pliki cookie (adjust cookies)
    //  zarządzaj plikami cookie (manage cookies)
    /^(dostosuj|s?personalizuj|chcę dostosować|zarządzaj) ?(moje|moimi)? ?(ustawieniami|preferencjami)? ?(zgody|wybory|(plik(i|ami|ów))? cookies?)?$/,
    /^(preferencje|zarządzaj preferencjami)$/,
    /^(ustawienia|zmień ustawienia|zmiana ustawień|zarządzaj opcjami)$/,
    "centrum preferencji",
    /^chcę dokonać ustawień cookies\.$/,
    "dostosuj wyb\xF3r",
    "edytuj ustawienia",
    "konfiguracja zg\xF3d",
    "otw\xF3rz ustawienia",
    "personalizacja",
    "poka\u017C cele",
    "poka\u017C szczeg\xF3\u0142y",
    "szczeg\xF3\u0142y",
    "pozw\xF3l mi wybra\u0107",
    /^przejdź do ustawień plików cookies\.$/,
    "przejd\u017A do ustawie\u0144 prywatno\u015Bci",
    "przejd\u017A do ustawie\u0144",
    "skonfiguruj",
    "ustaw swoje wybory",
    "ustawienia ciasteczek",
    "ustawienia prywatno\u015Bci",
    "ustawienia zaawansowane",
    "ustawienia zgody",
    /^ustawienia(ch)?( plików)? cookies?$/,
    "ustawieniach",
    "ustawie\u0144 zaawansowanych",
    "wi\u0119cej opcji",
    "wi\u0119cej ustawie\u0144",
    /^wybierz, jakie pliki cookies chcesz zaakceptować\.$/,
    "zaawansowane",
    "zarz\u0105dzaj zgodami dotycz\u0105cymi plik\xF3w cookies",
    "zarz\u0105dzaj zgodami",
    "zarz\u0105dzania zgodami",
    "zarz\u0105dzanie opcjami",
    "zarz\u0105dzanie preferencjami",
    "zarz\u0105dzanie ustawieniami plik\xF3w cookie",
    "zmieniam ustawienia",
    "zmieniam zgody",
    "zmie\u0144 swoje preferencje",
    /^zmień ustawienia( plików)? cookies?$/,
    "zmie\u0144 zgody",
    "zobacz preferencje",
    // Russian (RU)
    // e.g. "настроить", "настройки куки", "параметры конфиденциальности"; \w does not match Cyrillic
    /^\s*((мои|моими|свои|своими)\s+)?(настро[а-яё]+|парамет[а-яё]+|предпочтени[а-яё]+)([\s-]+(мои|моими|свои|своими|файл[а-яё]*|cookie|куки[а-яё]*|конфиденциальност[а-яё]*|согласи[а-яё]*|приватност[а-яё]*))*\s*$/is,
    // e.g. "управление файлами cookie", "изменить настройки", "выбрать категории"
    // "подробн" is deliberately excluded: it would also match the "подробнее о cookie" policy link
    /^\s*(управл[а-яё]+|измен[а-яё]+|выбрать|персонализ[а-яё]+|расширенн[а-яё]+|индивидуальн[а-яё]+)[\s-]+.{0,20}(настройк[а-яё]*|парамет[а-яё]*|предпочтени[а-яё]*|категори[а-яё]*|файл[а-яё]*|cookie|куки[а-яё]*|согласи[а-яё]*|конфиденциальност[а-яё]*)\s*$/is,
    "\u043F\u043E\u0434\u0440\u043E\u0431\u043D\u044B\u0435 \u043D\u0430\u0441\u0442\u0440\u043E\u0439\u043A\u0438",
    // Italian (IT)
    "personalizza cookie",
    // English (EN)
    "advanced settings",
    "consent settings",
    /^details (anzeigen|zeigen|section)$/,
    "no, adjust",
    "personalize",
    "plus doptions",
    "privacy manager"
  ];
  var ACCEPT_PATTERNS = [
    // EN accept/agree/allow/consent/enable (+ all/cookies/selection/continue/close/proceed...).
    // The negative lookahead avoids essential-only/reject wording (those are reject).
    /^(?!.*\b(essential|necessary|required|functional|minimal|reject|deny|refuse|decline|only|dismiss)\b)(?!.*all cookies continue)(yes,?\s+)?(i\s+)?(accept|agree|allow|consent|enable)(\s+(to\s+)?(all( cookies)?|cookies|selection|selected( cookies)?|everything|recommended( cookies| settings)?|optional( cookies)?|additional cookies|analytics cookies))?(\s+(and\s+)?(continue|close|proceed|save))?\s*$/is,
    /^continue (and accept|using cookies|with (all|recommended cookies|cookies))$/is,
    // DE accept verbs
    /^(alle[sn]?\s+|allem\s+|ich\s+|cookies\s+|ausgewählte\s+|webanalyse\s+)?(cookies?\s+)?(akzeptieren|annehmen|zustimmen|zulassen|erlauben|einwilligen|aktivieren|auswählen)(\s+(und\s+)?(weiter|schlie(ß|ss)en))?\s*$/is,
    /^((meine\s+)?auswahl|alle)\s+(bestätigen|akzeptieren|auswählen)$/is,
    /^(alle[nm]?\s+)?(zustimmen|einverstanden|einwilligung|zustimmung)$/is,
    /^ich (bin einverstanden|akzeptiere( alle)?|stimme zu)$/is,
    // NL accept verbs
    /^(ja,?\s+)?(alle[s]?\s+|ik\s+)?(cookies?\s+)?(accepteer|accepteren|toestaan|aanvaard|aanvaarden|ga akkoord|akkoord)(\s+((en\s+)?sluiten|en\s+(doorgaan|verdergaan)|cookies|alle))?\s*$/is,
    /^(selectie (accepteren|toestaan)|accepteer (selectie|alle)|alle (toestaan|accepteren|aanvaarden)|ja, (dat is prima|prima|alles toestaan|accepteren|ik accepteer cookies|ik ga akkoord)|is goed)$/is,
    // FR accept verbs
    /^(oui,?\s+)?(je\s+)?(tout\s+)?(accepter|jaccepte|autoriser)(\s+(tout|tous les (cookies|témoins)|les (cookies|témoins)|la sélection|et (continuer|fermer|poursuivre)))?\s*$/is,
    /^(oui, (jaccepte|je suis daccord)|jaccepte (les cookies|lutilisation de cookies)|accepter (continuer|et poursuivre)|continuer et accepter|fermer et accepter)$/is,
    // ES/CA accept verbs
    /^(sí,?\s+|si,?\s+)?(aceptar|acepta|permitir|permitirlas|consentir|estoy de acuerdo|de acuerdo|estic dacord)(\s+(todo|todas( las cookies)?|cookies|la selección|selección|y (cerrar|continuar|seguir( leyendo)?|leer gratis)))?\s*$/is,
    // save / submit selection / preferences (accept semantics; acknowledge catches "guardar configuración/selección" first)
    /^(save|store|submit|guardar|sauvegarder|zapisz|opslaan|bewaar)\b.{0,25}(preference|setting|selection|choice|mes choix|cookie|voorkeur|keuze|ustawien|zgod)/is,
    /^((meine\s+)?auswahl|einstellungen|einwilligung|voorkeuren|instellingen|selectie|keuzes)\s+(speichern|opslaan)$/is,
    /i (accept|allow)( all)?/is,
    "yes",
    /accept all above/is,
    "close and accept",
    /(^|\s)accept all$/is,
    "im ok with that",
    // Spanish (ES)
    /^acept(ar|o)( cookies)?$/,
    /^acept(o|ar) todas las cookies$/,
    "aceptar cookies opcionales",
    "aceptar gratis",
    "aceptar las cookies",
    "aceptar todas cookies",
    "aceptar todas y cerrar",
    "aceptar todas y continuar",
    "aceptar todo y cerrar",
    /^aceptar y (continuar|seguir|navegar)( gratis)?$/,
    "aceptar y seguir navegando",
    "aceptarlas todas",
    "guardar preferencias",
    "ok, las acepto",
    /^s[íi], acepto todas las cookies$/,
    /^s[íi], acepto$/,
    /^s[íi], estoy de acuerdo$/,
    "x aceptar y cerrar",
    // Catalan (CA)
    /^accept(ar|o)( cookies)?$/,
    "accepta",
    "accepta totes les cookies",
    "accepta-ho tot",
    // FR/CA "d'accord" / "d'acord"
    /^dac?cord( fermer)?$/is,
    "accepta-les totes",
    "acceptar galetes",
    "acceptar i tancar",
    "acceptar tot",
    "acepta-les totes",
    "permet-les totes",
    "permetre totes les cookies",
    "permetre la selecci\xF3",
    // Basque (EU)
    /^denak? onartu$/,
    /^onartu \(cookie\)$/,
    "onartu cookieak",
    "onartu",
    // Portuguese (PT)
    "aceitar cookies",
    "aceitar",
    "de acordo",
    // French (FR)
    /^accepter (tout|tous les cookies|fermer)$/,
    // German (DE)
    /^(alles akzeptieren|alle zulassen|auswahl erlauben|cookies zulassen|einverstanden|einwilligung|zustimmen|zustimmung)$/,
    // Dutch (NL)
    /^(accepteer (alles|alle cookies)|alles (accepteren|toestaan)|alle cookies (accepteren|toestaan))$/,
    // Czech (CS)
    "souhlas\xEDm",
    // Polish (PL)
    // examples:
    //  akceptuj cookies (Accept cookies)
    //  akceptuj wszystkie pliki cookie (Accept all cookies)
    /^(zaakceptuj|akceptuj[eę]|akceptuj) ?(wszystkie|wszystko)?( pliki)? ?(zgody|ciasteczka|cookies?)?$/,
    "akceptowanie plik\xF3w cookie",
    "akceptuj wybrane",
    "akceptuj i zamknij",
    "akceptuj wszystkie i przejd\u017A do serwisu",
    "akceptuj\u0119 i przechodz\u0119 do serwisu",
    "akceptuj\u0119 polityk\u0119 plik\xF3w cookies i przechodz\u0119 do strony",
    "akceptuj\u0119 ustawienia cookies",
    "akceptuj\u0119 wszystkie i korzystam z us\u0142ug",
    "akceptuj\u0119!",
    "ok, zgadzam si\u0119",
    "potwierdzam wszystkie",
    "tak",
    "tak, zgadzam si\u0119 na wszystkie pliki cookie",
    "tak, zgadzam si\u0119",
    "wyra\u017A zgod\u0119 na wszystko",
    "wyra\u017Cam zgod\u0119 na wszystkie",
    "wyra\u017Cam zgod\u0119",
    "w\u0142\u0105cz wszystkie ciasteczka",
    "zaakceptuj i kontynuuj",
    "zaakceptuj i zamknij",
    "zaakceptuj wszystkie i przejd\u017A do serwisu",
    "zaakceptuj wszystkie zgody i wejd\u017A do serwisu",
    "zaakceptuj wszystkie zgody i zapisz",
    "zatwierd\u017A",
    "zezwolenie na wszystkie",
    "zezw\xF3l na wszystkie ciasteczka",
    "zezw\xF3l na wszystkie cookies",
    "zezw\xF3l na wszystkie pliki cookies",
    "zezw\xF3l na wszystkie",
    "zezw\xF3l na wyb\xF3r",
    "zezw\xF3l",
    "zgadzam si\u0119 na wszystkie",
    "zgadzam si\u0119",
    "zgoda na wszystkie",
    "zgoda",
    "zaakceptuj wybrane",
    "zezw\xF3l na wybrane",
    "zgoda na wybrane",
    // Russian (RU)
    // e.g. "принять всё", "принять все файлы cookie", "разрешить куки", "я согласен"
    // confirm/save wording (подтвердить, сохранить) is acknowledge, not accept
    /^\s*(да,?\s+)?(я\s+)?(принять|принима[а-яё]+|соглас[а-яё]+|разрешить|разреша[а-яё]+)(\s+(вс[её]|(все\s+)?(файлы[\s-]+)?(cookie|куки)([\s-]+файл[а-яё]*)?|выбранные|выбор))?\s*$/is,
    "\u043F\u0440\u0438\u043D\u044F\u0442\u044C",
    // Turkish (TR)
    "kabul et",
    // Italian (IT)
    "accetta",
    "accetta tutti i cookie",
    "accetto tutti i cookie"
  ];
  var ACKNOWLEDGE_PATTERNS = [
    // close / dismiss the banner/dialog/message (multilingual). The negative lookahead avoids
    // accept/save phrases (e.g. "agree and close", "akkoord en sluiten", "speichern schließen").
    /^(?!.*\b(accept\w*|accepter|accepteer|accepteren|agree|allow|akkoord|aanvaard\w*|zustimm\w*|annehm\w*|akzeptier\w*|aceptar|acepta|permit\w*|consent\w*|einverstanden|zezw\w*|zgadzam|zgoda|guardar|opslaan|enregistrer|speicher\w*|zapisz)\b)(x\s+|nee,?\s+)?(close|dismiss|schlie(ß|ss)en|sluiten|afsluiten|fermer|cerrar|tanca|beenden|masquer|zamknij|ukryj)( (this|the|ce|le|el|de|des|het|la|een)?\s*(banner|bandeau|banier|bar|dialog|dialogue|disclaimer|window|okno|melding|message|notification|informa\w*|notificaci\w*|cookie\w*|bannière|rgpd|gdpr|hier|des cookies|de cookies|x))*\.?\s*$/is,
    // "ok" / "okay" / "oké" (optionally followed by a short acknowledgement)
    /^(ok|okay|oké|okey|k)([ .!,]*)(got it|verstanden|compris|rozumiem|thanks|gracias|ik begrijp( dat| het)?|continue to website|pour moi|fermer)?[ .!]*$/is,
    // "understood" / "got it" / "that's ok" (multilingual)
    /^(i understand|understood|got it|thats (ok|fine|okay)|alright|alles klar|in ordnung|verstanden|ich verstehe|ho capito|jag förstår|begrepen|jai compris|je comprends|compris|ik begrijp het|ik snap het|entendido|c(e)?st ok pour moi)[ !.,]*(merci|bedankt|dismiss this banner)?[ !.]*$/is,
    // confirm
    /^(confirm|bestätigen|bevestigen|confirmar|potwierdź)[ !.]*$/is,
    // neutral "continue" without accept/reject wording
    /^(continuer|poursuivre|doorgaan|ga verder)$/is,
    // e.g. "continue browsing", "continue to browse the site"
    /^continue (to )?brows(e|ing)( (the|our) (site|website))?$/is,
    // German "hide", e.g. "ausblenden", "hinweis ausblenden", "ok. ausblenden."
    /^(ok[ .!,]*)?(hinweis )?ausblenden[ .!]*$/is,
    "continue",
    "x",
    /^got it!?$/,
    "acknowledge",
    // notice-only banner with no choice
    "i agree, dismiss this banner",
    /^close (banner|cookie notification)$/is,
    /understood$/is,
    "confirm my choices",
    // German (DE)
    "speichern schlie\xDFen",
    // Spanish (ES)
    /^.?( lo)?(entendido|entiendo).?$/s,
    "aceptar seleccionadas",
    "continuar",
    "guardar configuraci\xF3n",
    "guardar selecci\xF3n",
    "guardar y cerrar",
    "ir al contenido principal",
    "seguir",
    "vale",
    "\xA1vamos!",
    // Catalan (CA)
    /^(ho )?(entenc|entès|entesos)[ !.]*$/s,
    // Polish (PL)
    "kontynuuj",
    "ok, zrozumia\u0142em",
    /^ok.? rozumiem.?$/s,
    "rozumiem!",
    "rozumiem",
    "rozumiem, nie pokazuj wi\u0119cej",
    "w porz\u0105dku!",
    "w porz\u0105dku",
    /^zamknij informację o( plikach)? cookies$/,
    "zapisz i zamknij",
    // Russian (RU)
    // e.g. "понятно", "всё понятно", "хорошо", "ясно"; \w does not match Cyrillic
    /^\s*(ок|окей|хорошо|ясно|(вс[её]\s+)?(понятно|понял[аи]?))[!.]*\s*$/is,
    // e.g. "закрыть", "закрыть уведомление о cookie"
    /^\s*закрыть([\s-]+(это|эту|баннер|уведомлени[а-яё]*|окно|сообщени[а-яё]*|плашк[а-яё]*|информаци[а-яё]*)){0,2}([\s-]+(о|об)[\s-]+(cookie|куки[а-яё]*|файл[а-яё]*[\s-]+cookie))?\s*$/is,
    // e.g. "больше не показывать", "не показывать снова"
    /^\s*(больше\s+не\s+показывать|не\s+показывать(\s+(снова|больше|это\s+сообщение))?)\s*$/is,
    // e.g. "подтвердить", "подтверждаю выбор", "сохранить настройки", "сохранить и закрыть"
    /^\s*(подтвер(дить|ждаю|ждени[а-яё]*)|сохран(ить|яю|ение))([\s-]+(мой|мои|моё|свой|свои|своё)?[\s-]*(выбор[а-яё]*|настройк[а-яё]*|парамет[а-яё]*|предпочтени[а-яё]*|согласи[а-яё]*))?([\s-]+и[\s-]+(закрыть|продолжить))?\s*$/is,
    "\u043F\u0440\u043E\u0434\u043E\u043B\u0436\u0438\u0442\u044C",
    // Japanese (JA)
    // e.g. "閉じる" (close), "確認" / "確認しました" (confirmed), "了解" (understood), "確認して閉じる";
    // not "同意して閉じる" (agree and close) or the verb "確認する" (confirm)
    /^(確認|了解)(しました)?$|^((確認|了解)して)?閉じる$/
  ];

  // lib/heuristic-negatives.ts
  var COOKIE_CHOICE = [
    "\\b(?:accept|reject|decline|refuse|deny|allow|manage|customi[sz]e)\\b[^\\n]{0,25}\\bcookies?\\b",
    "\\b(?:reject|decline|deny|refuse) all\\b",
    "\\b(?:essential|necessary|required) (?:cookies )?only\\b|\\bonly (?:essential|necessary|required)\\b",
    "\\bcookies? (?:notice|settings|preferences|banner)\\b",
    "\\b(?:alle )?(?:cookies )?ablehnen\\b",
    "\\b(?:alles |alle cookies )?(?:weigeren|weiger|afwijzen)\\b",
    "\\b(?:tout )?refuser\\b",
    "\\brechazar(?: todas?)?\\b",
    "\\brifiuta(?: tutti)?\\b",
    // purposes and vendors as a button or heading line: some consent dialogs ask "under 18?"
    "^[^\\n]{0,40}\\b(?:purposes|finalit\xE9s|prop\xF3sitos|zwecke|doeleinden|finalit\xE0|vendors|fournisseurs|proveedores|leveranciers|fornitori)(?!\\w)[^\\n]{0,10}$",
    "\\b(?:legitimate (?:business )?interest|int\xE9r\xEAt l\xE9gitime|inter\xE9s leg\xEDtimo|berechtigtes interesse|gerechtvaardigd belang|legittimo interesse)\\b",
    "\\b(?:we|nous|wir|wij|noi|nosotros) (?:and|et|und|en|e|y) (?:our|nos|unsere|onze|i nostri|nuestros) (?:\\d+ )?(?:partners|partenaires|partner|socios)\\b"
  ].join("|");
  var BARE_ACCEPT = [
    "\\b(?:accept|allow) all\\b",
    "\\b(?:alle )?(?:cookies )?(?:akzeptieren|erlauben|zulassen)\\b",
    "\\b(?:alles |alle cookies )?(?:accepteren|accepteer|toestaan)\\b",
    "\\b(?:tout )?accepter\\b",
    "\\baceptar(?: todas?)?\\b",
    "\\baccetta(?: tutti)?\\b"
  ].join("|");
  var COOKIE_CHOICE_RE = new RegExp(COOKIE_CHOICE, "im");
  var CONSENT_CHOICE = new RegExp(`${COOKIE_CHOICE}|${BARE_ACCEPT}`, "im");
  var AGE_WORDING = new RegExp(
    [
      "\\b(?:over|above|at least|older than|minimum(?: age of)?)\\s*(?:18|21|eighteen)\\b",
      // "18+" only with age words after it: a bare "18+" also appears in cookie banners on adult sites
      "\\b(?:18|21)\\+?\\s*(?:years?(?: of age| old)?|yo|or older|or over)\\b",
      "\\b(?:you|users?|visitors?) must be (?:over |above |at least )?(?:18|21)\\b",
      "\\b(?:i'?m|i am) (?:over |at least )?(?:18|21)\\b",
      "\\bage (?:verification|confirmation|check|gate|restriction)\\b",
      "\\b(?:adults? only|adult[\\s-](?:oriented|content|material|website)|legal age|age of majority|not a minor|minors)\\b",
      "\\b(?:18|21) jahre\\b",
      "\\balters(?:beschr\xE4nkung|best\xE4tigung|verifikation|pr\xFCfung|kontrolle)",
      "\\b(?:vollj\xE4hrig|f\xFCr erwachsene|minderj\xE4hrige)\\b",
      "\\b(?:18|21) jaar\\b",
      "\\b(?:volwassenen|meerderjarig|minderjarigen|leeftijdsverificatie)\\b",
      "\\b(?:18|21) ans\\b",
      // no \\b before an accented letter: without the u flag it is not a word character
      "\\b(?:pour adultes|v\xE9rification de l.\xE2ge|mineurs)\\b|\xE2ge l\xE9gal\\b",
      "\\b(?:18|21) a\xF1os\\b",
      "\\b(?:mayor(?:es)? de edad|menores de edad|para adultos|verificaci\xF3n de edad)\\b",
      "\\b(?:18|21) anni\\b",
      "\\b(?:maggiorenne|minorenni|per adulti)\\b|\\bverifica dell.et\xE0(?!\\w)"
    ].join("|"),
    "i"
  );
  var DISMISS_LINE = /^\s*(?:(?:yes,? )?(?:i )?(?:ok(?:ay)?|accept|agree|allow|decline|deny|reject|refuse|understand|acknowledge(?: the use of cookies)?|got it|understood)(?: all)?(?:,? (?:and|&) (?:continue|close))?(?: non-essential)?|close|dismiss|akzeptieren|zustimmen|verstanden|einverstanden|ablehnen|accepteren|akkoord|weigeren|accepter|j.accepte|d.accord|refuser|fermer|aceptar|acepto|rechazar|entendido|accetto|accetta|rifiuta|ho capito|chiudi)\s*[!.]?\s*$/im;
  var DISMISS_END = /[.!?]\s+(?:ok(?:ay)?|got it|i agree|accept)\s*!?\s*$|\[\s*[x×]\s*\]|^\s*[x×✕]\s*$/im;
  var NOTICE_CONTROL = new RegExp(`${CONSENT_CHOICE.source}|${DISMISS_LINE.source}|${DISMISS_END.source}`, "im");
  var LEAVE_LINE = /^\s*(?:(?:no,? )?(?:i )?(?:want to )?(?:leave|exit|verlassen|quitter|sortir|salir|abandonar|esci|uscire|verlaten)\b[^\n]{0,30}|no,? take me away|(?:seite|hier) verlassen|(?:i am|i'm|ich bin|ik ben|je suis|soy|sono) (?:under|unter|onder|jonger dan|menor de(?: edad)?|minorenne|mineur)\b[^\n]{0,10})\s*[!.]?\s*$/im;
  var NOTICE_OWN_CONTROL = new RegExp(
    [
      "\\bcookies? verwalten\\b|\\bcookie-?(?:einstellungen|pr\xE4ferenzen)\\b|\\beinstellungen verwalten\\b",
      "\\bconfigura(?:r|ci\xF3n de)(?: las)? cookies\\b|\\bgestionar(?: las)? cookies\\b|\\bpersonalizar(?: las)? cookies\\b",
      "\\bparam[\xE9e]trer(?: les)? cookies\\b|\\bparam[\xE8e]tres(?: des)? cookies\\b|\\bg[\xE9e]rer(?: les)? cookies\\b|\\bpersonnaliser(?: les)? cookies\\b",
      "\\bgestisci(?: i)? cookie|\\bimpostazioni(?: dei| sui)? cookie|\\bpersonalizza(?: i)? cookie",
      "\\bcookie-?instellingen\\b|\\bcookies? beheren\\b|\\bvoorkeuren (?:beheren|aanpassen)\\b",
      "^\\s*(?:customi[sz]e|personnaliser|param\xE9trer|personalizar|configurar|personalizza|anpassen|aanpassen|meer opties|more options|weitere optionen|plus d.options|m\xE1s opciones|altre opzioni|manage (?:options|preferences|choices))\\s*$",
      "^\\s*close (?:this|the) (?:popup|banner|notice|message)\\s*$"
    ].join("|"),
    "im"
  );
  var ageGateUnless = (control) => (text) => !LEAVE_LINE.test(text) && (control.test(text) || NOTICE_OWN_CONTROL.test(text));
  var CONSENT_WORDS = /cookie|consent|track|partner|personali[sz]|advertis|analytic|privacy (?:options|choices|settings|rights)|do not sell|opt[- ]out/i;
  var LEGAL_AGREEMENT = /\b(?:end[- ]user licen[cs]e agreement|licen[cs]e agreement|limitation of liability|governing law|indemnif\w*|hereunder|disclaimers? of warrant\w*|warrant(?:y|ies) of merchantability)\b/i;
  var INVESTOR_GATE = /\beligible\s+counterpart(?:y|ies)\b|\bnot\s+(?:suitable|intended)\s+for\s+retail\s+(?:clients|investors)\b|\bconfirm\w*\s+(?:that\s+)?(?:you\s+are|i\s+am)\s+an?\s+(?:(?:professional|institutional|qualified|accredited|sophisticated)\s+(?:investor|client)|financial\s+(?:intermediary|advis[eo]r))\b/i;
  var DETECT_CONTEXT_NEGATIVES = [
    // popups with their own age confirmation are age gates, even when they mention cookies; a bare accept doesn't count
    // as a cookie choice here, since it may confirm the age
    { name: "age-gate-popup", pattern: AGE_WORDING, unless: ageGateUnless(COOKIE_CHOICE_RE), whole: true, input: "popup" },
    // a license or terms agreement may mention cookies, and its decline button must not be clicked as a cookie reject
    { name: "legal-agreement", pattern: LEGAL_AGREEMENT, whole: true, input: "popup" },
    // an investor eligibility gate may mention cookies, and its decline button must not be clicked as a cookie reject
    { name: "investor-gate", pattern: INVESTOR_GATE, whole: true, input: "popup" },
    // page text next to an age gate, unless a consent control is there too
    { name: "age-gate", pattern: AGE_WORDING, unless: ageGateUnless(NOTICE_CONTROL), lines: [4, 5], input: "page" },
    // terms of use need cookie or consent wording; a privacy-policy-only notice needs that or a button
    {
      name: "terms-without-consent",
      pattern: /\bterms\b|\bconditions\b/i,
      unless: CONSENT_WORDS,
      appliesTo: [BY_CONTINUING_PRIVACY]
    },
    {
      name: "privacy-without-control",
      unless: new RegExp(`${CONSENT_WORDS.source}|${DISMISS_LINE.source}`, "im"),
      appliesTo: [BY_CONTINUING_PRIVACY]
    },
    // a cookie policy link among short footer link lines
    {
      name: "footer-link",
      pattern: /^[^.!?:\n]{0,60}\n[\s]*\n?[^.!?:\s][^.!?:\n]{0,59}(?:\n|$)/,
      unless: NOTICE_CONTROL,
      lines: [0, 2],
      input: "page",
      appliesTo: [USE_OF_COOKIES, VERWENDUNG_VON_COOKIES, UTILISATION_DES_COOKIES, GEBRUIK_VAN_COOKIES]
    },
    {
      name: "acceptez-terms",
      pattern: /conditions (?:générales )?d.utilisation|\bcgu\b/i,
      unless: /cookie|témoin|traceur|partenaire/i,
      appliesTo: [ACCEPTEZ_UTILISATION]
    },
    // the same sentence is also a footer line with only a "learn more" link
    {
      name: "de-cookie-verb-needs-control",
      unless: NOTICE_CONTROL,
      lines: [1, 6],
      input: "page",
      appliesTo: [DE_COOKIE_VERB, DE_THIS_SITE_COOKIES, DE_SITE_USES_COOKIES]
    }
  ];

  // lib/heuristic-literals.ts
  var DETECT_PATTERN_LITERALS = [
    ["accept cookies"],
    ["only necessary cookies"],
    [],
    ["by using "],
    ["by clicking"],
    ["accept all cookies"],
    ["reject non-"],
    ["cookies "],
    [" cookies on your "],
    ["your consent to "],
    ["you agree to "],
    ["blocking some types of cookies"],
    ["powered by usercentrics", "realisiert mit", "realized with"],
    [],
    [" cookie"],
    ["cookie files"],
    ["cookies"],
    ["cookies?"],
    ["we are using cookies"],
    ["use of cookies"],
    ["website uses cookies to enhance your browsing experience"],
    ["cookies"],
    [" technologies"],
    ["such as cookies"],
    ["read more about"],
    ["consent to"],
    ["we and our "],
    ["information"],
    ["store and/or access information"],
    ["personalised ads and content, ad and content measurement"],
    [" and/or access"],
    ["and our partners ask for your consent"],
    ["we and "],
    ["partners", "partnern", "partner", "partenaires", "socios", "vendors", "fornitori"],
    ["partner"],
    ["technolog"],
    ["cookies"],
    ["cookies"],
    ["optional", "additional", "non-essential"],
    ["storing of cookies", "placed cookies"],
    [" on your device", "access and store "],
    ["we use "],
    ["out of "],
    ["out of the sale"],
    ["this website or its third"],
    ["information"],
    ["rights with regard to the sale"],
    ["we use technologies "],
    ["party tools to collect information"],
    ["continue reading with advertising", " tracking"],
    ["consent and continue"],
    ["store or retrieve information on your browser", "stock\xE9es dans votre navigateur ou r\xE9cup\xE9r\xE9es"],
    ["we have cookies"],
    [" your consent at any time", "einwilligung jederzeit widerrufen"],
    ["analytics ", "we use google analytics"],
    [" consenso"],
    ["accept or "],
    ["utilisons"],
    ["cookies"],
    ["consentement"],
    ["partenaires"],
    ["publicit\xE9s"],
    ["utilise"],
    ["utilisent"],
    ["stocker"],
    ["consentement"],
    ["consentement"],
    ["utilisation"],
    ["technologies"],
    ["utilisation"],
    ["continuer sans accepter"],
    [" tous les cookies"],
    ["je refuse"],
    ["refuser et continuer"],
    ["en cliquant sur"],
    ["vous consentez"],
    ["accepter ou refuser "],
    ["les cookies nous "],
    ["optionnels", "publicitaires", "non essentiels"],
    ["seulement n\xE9cessaires"],
    ["je d\xE9sactive les finalit\xE9s non essentielles"],
    ["cookies essentiels uniquement"],
    ["n\xE9cessaires uniquement"],
    ["stocker", "stockons"],
    ["nos partenaires demandent votre consentement"],
    ["consentez \xE0 l", " cookies"],
    ["les cookies nous permettent", "nos partenaires et nous"],
    ["accepter "],
    ["on utilise", "nous utilisons"],
    ["naviguant", "poursuivant"],
    [],
    ["confidentialit\xE9"],
    ["verwenden"],
    ["partner"],
    ["zugriff auf informationen auf"],
    ["werbeleistung"],
    ["cookies"],
    ["verwendung"],
    ["cookies"],
    ["verwendet"],
    ["cookies"],
    ["auswahl"],
    ["technologien"],
    ["verwenden"],
    ["zus\xE4tzliche", "essenzielle", "funktionale", "notwendige", "erforderliche"],
    ["einwilligung", "zustimmung", "cookies"],
    ["ablehnen"],
    ["nur funktionale cookies akzeptieren"],
    ["optionale ablehnen"],
    ["zustimmung verweigern"],
    ["speichern und/oder "],
    ["unsere partner bitten um ihre zustimmung"],
    [" cookies"],
    ["cookies "],
    [" zum einsatz", "einsatz von cookies"],
    ["einverstanden", "einverstanden"],
    ["akzeptieren", "zulassen", "erlauben", "zustimmen"],
    ["zustimmen und weiter", " ohne zu "],
    ["einwilligung", "zustimmung", "zustimmung", "einwilligung"],
    ["tracking-technologien"],
    ["cookies"],
    ["cookies"],
    ["cookies"],
    ["cookies"],
    ["datenschutz"],
    ["verwendung "],
    ["mit werbetracking weiterlesen", "weiter mit werbung", "con tracking e annunci"],
    ["cookies"],
    [],
    ["analyse", "statistik"],
    ["marketing", "tracking"],
    ["cookies oder "],
    ["stimmen sie", "gestatten sie", "willigen sie", "erkl\xE4ren sie sich"],
    ["ben\xF6tigen wir "],
    ["einwilligung", "zustimmung", "einwilligung", "zustimmung"],
    ["welche cookies sie "],
    ["cookie"],
    ["in form von cookies", "blockierung bestimmter arten von cookies"],
    ["notwendige", "essenzielle", "funktionale"],
    ["cookies"],
    ["zwecken und anbietern"],
    ["weiter ohne akzeptanz"],
    ["gebruik"],
    ["gebruiken"],
    ["vergelijkbare"],
    ["afwijzen", "weigeren", "verwerpen"],
    ["noodzakelijk"],
    ["cookies weigeren"],
    ["cookies"],
    ["doorgaan zonder "],
    ["optionele", "functionele", "functioneel", "noodzakelijke", "essenti\xEBle", "standaard"],
    [],
    ["onze partners vragen om "],
    ["wij en onze "],
    [" cookies"],
    ["accepteer alle cookies"],
    ["analytische", "functionele", "essenti\xEBle", "noodzakelijke"],
    [],
    ["ervaring", "gebruikerservaring"],
    ["gebruiken", "plaatsen"],
    ["gebruiken "],
    ["plaatsen van"],
    ["te blijven gebruiken"],
    ["te klikken"],
    ["alle cookies accepteren"],
    ["toestemming voor "],
    [" contin"],
    ["cookie"],
    [" uso de cookies"],
    ["usa cookies de google"],
    [" uso de cookies"],
    ["al utilizar nuestro sitio web"],
    ["almacenar la informaci\xF3n en un dispositivo y"],
    [" utiliza"],
    ["cookies propias y de"],
    ["son necesarias"],
    [" cookie"],
    ["navegando"],
    ["nosotros y nuestros"],
    ["recopilamos y almacenamos datos de usted y de su dispositivo"],
    ["utilizamos tecnolog"],
    ["almacenar", "almacenamos"],
    ["nuestros socios solicitan su consentimiento"],
    ["tanto nosotros como", "nosotros y"],
    ["continuar sin aceptar", "solo las necesarias"],
    ["uso de "],
    ["cookies "],
    ["las cookies nos "],
    ["instalamos", "empleamos"],
    ["cookies", "necesitamos usar cookies"],
    ["al hacer clic en"],
    [" todas las cookies"],
    ["estrictamente necesarias"],
    ["almacenar o acceder a "],
    ["as de seguimiento"],
    ["cookie"],
    ["u\u017Cywa\u0107", "u\u017Cywamy"],
    ["cele przetwarzania twoich danych przez zaufanych partner\xF3w iab"],
    ["dzi\u0119ki "],
    [" plik\xF3w cookie"],
    ["korzystamy z technologii, takich jak pliki cookie"],
    ["korzystamy"],
    ["niekt\xF3re pliki cookies"],
    ["pliki cookies i pokrewne im technologie umo\u017Cliwiaj\u0105 poprawne dzia\u0142anie strony i pomagaj\u0105 nam dostosowa\u0107 ofert\u0119 do twoich potrzeb"],
    ["przechowywanie informacji na urz\u0105dzeniu lub dost\u0119p do nich"],
    ["przechowywanie plik\xF3w cookie na swoim urz\u0105dzeniu"],
    ["przechowywa\u0107 i uzyskiwa\u0107 dost\u0119p do informacji na twoich urz\u0105dzeniach"],
    ["przetwarzamy"],
    [" u\u017Cywa "],
    ["ta strona korzysta z ciasteczek"],
    ["uzyskujemy dost\u0119p i przechowujemy informacje na urz\u0105dzeniu"],
    ["u\u017Cywa plik"],
    ["u\u017Cywamy plik\xF3w"],
    ["wykorzystuj\u0105 "],
    ["za pomoc\u0105 plik\xF3w cookies"],
    ["zgod\u0105 my i nasi partnerzy mo\u017Cemy wykorzystywa\u0107 precyzyjne dane geolokalizacyjne i identyfikacj\u0119"],
    ["cookies pr\xF2pies i de tercers"],
    ["utilitzem galetes"],
    ["\xFAnicament utilitza galetes pr\xF2pies amb finalitat t\xE8cnica"],
    ["este lloc web utilitza nom\xE9s cookies t\xE8cniques necess\xE0ries per al seu funcionament"],
    ["de personalitzaci\xF3 i an\xE0lisi"],
    ["utilitzem cookies i altres tecnologies"],
    ["cookies", "galetes"],
    ["cookie propio eta hirugarrenenak helburu teknikoarekin erabiltzen ditu"],
    ["cookie propioak eta hirugarrenen cookieak erabiltzen ditugu"],
    ["cookie propioak eta hirugarrenenak helburu teknikoarekin erabiltzen ditu"],
    ["ak erabiltzen ditu"],
    ["cookieak erabiltzen ditu"],
    [" bazkideek cookieak eta identifikadoreak erabiltzen ditugu"],
    ["norberaren eta hirugarrenen cookie"],
    ["web orri honek cookieak erabiltzen ditu"],
    ["webgune honek cookie propioak eta hirugarrenen cookie-fitxategiak erabiltzen ditu"],
    ["empregamos cookies propias"],
    ["este portal emprega cookies propias ou de terceiros con fins anal\xEDticos"],
    ["\u0438\u0441\u043F\u043E\u043B\u044C\u0437\u0443"],
    ["\u0438\u0441\u043F\u043E\u043B\u044C\u0437\u0443"],
    ["cookie", "\u043A\u0443\u043A\u0438"],
    ["\u0442\u0435\u0445\u043D\u043E\u043B\u043E\u0433\u0438"],
    ["cookie", "\u043A\u0443\u043A\u0438"],
    [],
    ["\u0431\u0440\u0430\u0443\u0437\u0435\u0440"],
    ["usiamo", "utilizziamo"],
    ["cookie"],
    ["noi e i nostri"],
    [" cookie"],
    [" cookie"],
    ["tecnici", "di profilazione", "di terze parti", "analitici", "statistici", "di marketing"],
    ["acconsent", "accett"],
    [" navigazione"],
    [" senza accettare"],
    ["rifiuta e abbonati"],
    ["consenso "],
    [" nostri "],
    ["terze parti selezionate"],
    ["archiviare", "archiviamo", "memorizzare", "memorizziamo"],
    [" dei cookie"],
    ["utilizz"],
    ["questo", "il nostro"],
    ["tecnologie "],
    ["cliccando su"],
    [" tutti i cookie"],
    ["noi e i nostri "],
    ["essenziali", "necessari"],
    ["anv\xE4nder"],
    ["cookies", "kakor"],
    ["anv\xE4nds ", "anv\xE4nds"],
    ["anv\xE4ndning", "anv\xE4ndningen", "anv\xE4ndandet"],
    ["godk\xE4nn", "accepter", "till\xE5t", "du till\xE5ter"],
    [" n\xF6dv\xE4ndiga"],
    ["lagra och/eller "],
    [" partner"],
    ["tekniker "],
    ["cookie", "\u30AF\u30C3\u30AD\u30FC"],
    ["\u95B2\u89A7\u5C65\u6B74", "\u7AEF\u672B\u60C5\u5831", "\u5229\u7528\u8005\u60C5\u5831"],
    [" cookies"],
    ["informasjonskapsler", "cookies"],
    ["vi benytter"],
    ["bruk av "]
  ];

  // lib/heuristic-prefilter.ts
  function literalIndex(all) {
    const distinct = [...new Set(all)].sort((a, b) => b.length - a.length);
    if (distinct.length === 0) {
      return { present: () => /* @__PURE__ */ new Set() };
    }
    const escape = (l) => l.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&");
    const any = new RegExp(`(?=(${distinct.map(escape).join("|")}))`, "g");
    const implies = /* @__PURE__ */ new Map();
    const impliedBy = (m) => {
      let list = implies.get(m);
      if (!list) {
        list = distinct.filter((l) => m.startsWith(l));
        implies.set(m, list);
      }
      return list;
    };
    return {
      present(lower) {
        const found = /* @__PURE__ */ new Set();
        for (const m of lower.matchAll(any)) {
          if (!found.has(m[1])) {
            impliedBy(m[1]).forEach((l) => found.add(l));
          }
        }
        return found;
      }
    };
  }

  // lib/heuristic-detect.ts
  var TEXT_LIMIT = 1e5;
  var DEFAULT_WINDOW = 150;
  var builtinLiterals;
  function literalsOf(pattern) {
    if (!builtinLiterals) {
      const fresh = DETECT_PATTERN_LITERALS.length === DETECT_PATTERNS.length;
      builtinLiterals = new Map(fresh ? DETECT_PATTERNS.map((p, i) => [patternOf(p), DETECT_PATTERN_LITERALS[i]]) : []);
    }
    return builtinLiterals.get(pattern) ?? [];
  }
  var index;
  var literalsIn = (lower) => (index ??= literalIndex(DETECT_PATTERN_LITERALS.flat())).present(lower);
  var truncate = (text) => (text || "").slice(0, TEXT_LIMIT);
  var forInput = (scoped, input) => !scoped.input || scoped.input === input;
  var stateless = (re) => new RegExp(re.source, re.flags.replace(/[gy]/g, ""));
  function toPredicate(test) {
    if (typeof test === "function") {
      return test;
    }
    const re = stateless(test);
    return (text) => re.test(text);
  }
  var compiledPatterns = /* @__PURE__ */ new WeakMap();
  var compiledNegatives = /* @__PURE__ */ new WeakMap();
  function compilePatterns(detectPatterns) {
    let compiled = compiledPatterns.get(detectPatterns);
    if (!compiled) {
      compiled = detectPatterns.map((p) => {
        const pattern = patternOf(p);
        const input = p instanceof RegExp ? void 0 : p.input;
        const global = pattern.flags.includes("g") ? pattern : new RegExp(pattern.source, `${pattern.flags}g`);
        return { id: pattern.toString(), pattern, global, input, literals: literalsOf(pattern) };
      });
      compiledPatterns.set(detectPatterns, compiled);
    }
    return compiled;
  }
  function compileNegatives(negatives) {
    let compiled = compiledNegatives.get(negatives);
    if (!compiled) {
      compiled = negatives.map((n) => {
        const pattern = n.pattern ? stateless(n.pattern) : null;
        const unless = n.unless ? toPredicate(n.unless) : null;
        return {
          ...n,
          hits: (context) => (!pattern || pattern.test(context)) && !(unless && unless(context)),
          applies: n.appliesTo ? new Set(n.appliesTo.map(String)) : null
        };
      });
      compiledNegatives.set(negatives, compiled);
    }
    return compiled;
  }
  function negativeContext(text, start, end, negative) {
    if (negative.whole) {
      return text;
    }
    if (negative.lines === void 0) {
      const w = negative.window ?? DEFAULT_WINDOW;
      return text.slice(Math.max(0, start - w), end + w);
    }
    const lineEnd = (i) => {
      const next = text.indexOf("\n", i);
      return next === -1 ? text.length : next;
    };
    const [before, after] = Array.isArray(negative.lines) ? negative.lines : [negative.lines, negative.lines];
    let from = start > 0 ? text.lastIndexOf("\n", start - 1) + 1 : 0;
    let to = lineEnd(end);
    for (let i = 0; i < before; i++) {
      from = from >= 2 ? text.lastIndexOf("\n", from - 2) + 1 : 0;
    }
    for (let i = 0; i < after; i++) {
      to = to < text.length ? lineEnd(to + 1) : to;
    }
    return text.slice(from, to);
  }
  function checkHeuristicPatterns(allText, input, options = {}) {
    return matchHeuristicPatterns(allText, input, options, false);
  }
  function hasHeuristicPatterns(allText, input, options = {}) {
    return matchHeuristicPatterns(allText, input, options, true).patterns.length > 0;
  }
  function matchHeuristicPatterns(allText, input, { patterns: detectPatterns = DETECT_PATTERNS, negatives = DETECT_CONTEXT_NEGATIVES }, firstOnly) {
    if (input !== void 0 && input !== "popup" && input !== "page") {
      const got = Array.isArray(input) ? "a pattern list (pass it as the `patterns` option)" : JSON.stringify(input);
      throw new TypeError(`heuristic input must be 'popup', 'page' or undefined, got ${got}`);
    }
    allText = truncate(allText);
    const patterns = [];
    const snippets2 = [];
    const suppressed = [];
    const applicable = compileNegatives(negatives).filter((n) => forInput(n, input));
    let present;
    const wholeHits = /* @__PURE__ */ new Map();
    const hitsAt = (n, start, end) => {
      if (!n.whole) {
        return n.hits(negativeContext(allText, start, end, n));
      }
      let hit = wholeHits.get(n);
      if (hit === void 0) {
        hit = n.hits(allText);
        wholeHits.set(n, hit);
      }
      return hit;
    };
    for (const d of compilePatterns(detectPatterns)) {
      if (!forInput(d, input)) {
        continue;
      }
      if (d.literals.length) {
        const inText = present ??= literalsIn(allText.toLowerCase());
        if (!d.literals.some((l) => inText.has(l))) {
          continue;
        }
      }
      const own = applicable.filter((n) => !n.applies || n.applies.has(d.id));
      const matched = [];
      const dropped = /* @__PURE__ */ new Set();
      let found = false;
      let kept = own.length === 0;
      for (const m of allText.matchAll(d.global)) {
        found = true;
        if (!kept) {
          const start = m.index ?? 0;
          const hit = own.find((n) => hitsAt(n, start, start + m[0].length));
          if (hit) {
            dropped.add(hit.name);
          } else {
            kept = true;
          }
        }
        if (kept && firstOnly) {
          break;
        }
        matched.push(m[0].substring(0, 200));
      }
      if (!found) {
        continue;
      }
      if (!kept) {
        dropped.forEach((negative) => suppressed.push({ pattern: d.id, negative }));
        continue;
      }
      patterns.push(d.id);
      if (firstOnly) {
        break;
      }
      snippets2.push(...matched);
    }
    return { patterns, snippets: snippets2, suppressed };
  }

  // lib/heuristic-classify.ts
  function classifyButtons(buttons) {
    for (const button of buttons) {
      button.regexClassification = classifyButtonTextRegex(button.text);
    }
  }
  function classifyPopup(buttons) {
    const { reject, settings, accept, acknowledge } = buttons.reduce(
      (acc, button) => {
        if (button.regexClassification && button.regexClassification !== "other") {
          acc[button.regexClassification]++;
        }
        return acc;
      },
      { reject: 0, settings: 0, accept: 0, acknowledge: 0 }
    );
    if (reject > 0) {
      return "reject";
    }
    if (settings > 0) {
      return "none";
    }
    if (acknowledge > 0) {
      return "tier1";
    }
    if (accept > 0) {
      return accept === 1 ? "tier2" : "none";
    }
    return "none";
  }
  function testButtonMatches(buttonText, matchPatterns, neverMatchPatterns) {
    if (!buttonText) {
      return false;
    }
    const cleanedButtonText = cleanButtonText(buttonText);
    return !neverMatchPatterns.some((p) => p instanceof RegExp && p.test(cleanedButtonText) || p === cleanedButtonText) && matchPatterns.some((p) => p instanceof RegExp && p.test(cleanedButtonText) || p === cleanedButtonText);
  }
  function cleanButtonText(buttonText) {
    let result = buttonText.toLowerCase();
    result = result.replace(/[“”"'/#&[\]→✕×⟩❯><✗×‘’›«»]+/g, "");
    result = result.replace(
      /[\u{1F600}-\u{1F64F}\u{1F300}-\u{1F5FF}\u{1F680}-\u{1F6FF}\u{1F1E0}-\u{1F1FF}\u2600-\u26FF\u2700-\u27BF\u{1F900}-\u{1F9FF}\u{1FA70}-\u{1FAFF}]/gu,
      ""
    );
    result = result.replace(/\n+/g, " ");
    result = result.replace(/\s+/g, " ");
    result = result.trim();
    return result;
  }
  function classifyButtonTextRegex(buttonText) {
    if (testButtonMatches(buttonText, REJECT_PATTERNS, BUTTON_NEVER_MATCH_PATTERNS)) {
      return "reject";
    }
    if (testButtonMatches(buttonText, SETTINGS_PATTERNS, BUTTON_NEVER_MATCH_PATTERNS)) {
      return "settings";
    }
    if (testButtonMatches(buttonText, ACCEPT_PATTERNS, BUTTON_NEVER_MATCH_PATTERNS)) {
      return "accept";
    }
    if (testButtonMatches(buttonText, ACKNOWLEDGE_PATTERNS, BUTTON_NEVER_MATCH_PATTERNS)) {
      return "acknowledge";
    }
    return "other";
  }

  // lib/heuristics.ts
  var BUTTON_LIKE_ELEMENT_SELECTOR = 'button, input[type="button"], input[type="submit"], a, [role="button"], [class*="button"]';
  var POPUP_SEARCH_MAX_TIME = 100;
  var FRAGMENT_NEGATIVES = DETECT_CONTEXT_NEGATIVES.filter((n) => !n.whole);
  var hasFragmentPatterns = (text) => hasHeuristicPatterns(text, "popup", { negatives: FRAGMENT_NEGATIVES });
  var ACCEPTED_LEVELS = {
    off: [],
    reject: ["reject"],
    tier1: ["reject", "tier1"],
    tier2: ["reject", "tier1", "tier2"]
  };
  function getActionablePopups(mode = "reject", timeout = POPUP_SEARCH_MAX_TIME, hitTest = false) {
    const acceptedLevels = ACCEPTED_LEVELS[mode];
    const isActionable = (popup) => acceptedLevels.includes(popup.regexClassification) && isConsentPopup(popup);
    const popups = searchPopups(timeout, hitTest, DEFAULT_HIT_TEST_GRID, true).filter(isActionable);
    return popups.sort((a, b) => classificationRank(a) - classificationRank(b));
  }
  function getPotentialPopups(timeout = POPUP_SEARCH_MAX_TIME, hitTest = false, hitTestGrid = DEFAULT_HIT_TEST_GRID) {
    return searchPopups(timeout, hitTest, hitTestGrid);
  }
  function searchPopups(timeout, hitTest, hitTestGrid, stopOnReject = false) {
    if (!isTopFrame()) {
      return getFramePopups();
    }
    const deadline = performance.now() + timeout;
    const hitTestPopups = hitTest ? findPopupsByHitTest(deadline, hitTestGrid) : [];
    if (stopOnReject && hitTestPopups.some((p) => p.regexClassification === "reject" && isConsentPopup(p))) {
      return hitTestPopups;
    }
    const walkPopups = collectPositionedPopups(deadline);
    return [...walkPopups, ...mergeWalkOverlaps(hitTestPopups, walkPopups)];
  }
  var consentPopups = /* @__PURE__ */ new WeakMap();
  function classificationRank(popup) {
    return ACCEPTED_LEVELS.tier2.indexOf(popup.regexClassification);
  }
  function isConsentPopup(popup) {
    if (!ACCEPTED_LEVELS.tier2.includes(popup.regexClassification)) {
      return false;
    }
    let result = consentPopups.get(popup);
    if (result === void 0) {
      const popupText = popup.text.trim();
      result = !!popupText && hasHeuristicPatterns(popupText, "popup");
      consentPopups.set(popup, result);
    }
    return result;
  }
  function mergeWalkOverlaps(hitTestPopups, walkPopups) {
    return hitTestPopups.filter((h) => {
      const hitIsConsent = isConsentPopup(h);
      const absorbs = (p) => !hitIsConsent || isConsentPopup(p) && classificationRank(p) <= classificationRank(h);
      const walkPopup = walkPopups.find((p) => composedOverlaps(p.element, h.element) && absorbs(p));
      if (walkPopup) {
        (walkPopup.hitPoints ??= []).push(...h.hitPoints ?? []);
      }
      return !walkPopup;
    });
  }
  function getFramePopups() {
    if (window.parent && window.parent !== window.top) {
      return [];
    }
    const frameElement = getFramePopupElement(document);
    const popup = frameElement && toPopupData(frameElement);
    if (!popup) {
      return [];
    }
    popup.source = "frame";
    return [popup];
  }
  function collectPositionedPopups(deadline) {
    const { elements, shadowHosts } = getPopupLikeElements(deadline);
    const potentialPopups = [];
    const expanded = [];
    for (const el of elements) {
      const popup = toPopupData(el, shadowHosts);
      if (!popup) {
        continue;
      }
      const root = performance.now() > deadline ? popup : expandPopupFragment(popup, shadowHosts);
      if (potentialPopups.some((p) => p.element === root.element)) {
        continue;
      }
      if (root !== popup) {
        expanded.push(root.element);
      }
      root.source = "walk";
      potentialPopups.push(root);
    }
    return potentialPopups.filter((p) => !expanded.some((root) => root !== p.element && composedContains(root, p.element)));
  }
  var DEFAULT_HIT_TEST_GRID = {
    columns: [0.1, 0.5, 0.9],
    // banners sit along the top and bottom edges and modals in the middle; rows 150px in added almost nothing in crawls
    edgeRows: [30, 90]
  };
  function findPopupsByHitTest(deadline, grid) {
    const climbed = /* @__PURE__ */ new Map();
    const found = [];
    const toPopup = (el) => el.querySelector(TEXT_ENTRY_SELECTOR) ? null : toPopupRoot(el);
    for (const [x, y] of getHitTestPoints(grid)) {
      if (performance.now() > deadline) {
        return found;
      }
      const path = [];
      let reached = null;
      const shouldStop = (el) => {
        if (climbed.has(el)) {
          reached = climbed.get(el) ?? null;
          return true;
        }
        const overlapped = found.find((p) => composedOverlaps(p.element, el));
        if (overlapped) {
          reached = composedContains(overlapped.element, el) ? overlapped : null;
          return true;
        }
        path.push(el);
        return false;
      };
      const hit = closestHTMLElement(deepElementFromPoint(x, y));
      const popup = climbToPopup(hit, MAX_HIT_TEST_CLIMB_DEPTH, toPopup, shouldStop);
      if (popup) {
        popup.source = "hitTest";
        found.push(popup);
        reached = popup;
      }
      for (const el of path) {
        climbed.set(el, reached);
      }
      if (reached) {
        (reached.hitPoints ??= []).push([x, y]);
      }
    }
    return found;
  }
  function getHitTestPoints(grid) {
    const { innerWidth: width, innerHeight: height } = window;
    const rows = [...grid.edgeRows, height / 2, ...grid.edgeRows.map((y) => height - y)].map((y) => Math.round(y));
    const ys = [...new Set(rows)].filter((y) => y >= 0 && y < height);
    return ys.flatMap((y) => grid.columns.map((column) => [Math.round(column * width), y]));
  }
  var TEXT_ENTRY_SELECTOR = 'textarea, input:not([type]), input[type="text"], input[type="email"], input[type="password"], input[type="search"], input[type="tel"], input[type="number"], input[type="url"]';
  function deepElementFromPoint(x, y) {
    let el = document.elementFromPoint(x, y);
    while (el?.shadowRoot) {
      const inner = el.shadowRoot.elementFromPoint(x, y);
      if (!inner || inner === el) {
        break;
      }
      el = inner;
    }
    return el;
  }
  function closestHTMLElement(el) {
    while (el && !(el instanceof HTMLElement)) {
      el = el.parentElement;
    }
    return el;
  }
  function toPopupData(el, shadowHosts, text = getElementText(el)) {
    if (!text) {
      return null;
    }
    const buttons = getButtonData(el, shadowHosts);
    classifyButtons(buttons);
    return { text, element: el, buttons, regexClassification: classifyPopup(buttons) };
  }
  function hasPopupButtons(text, buttons) {
    return !isOnlyButtonText(text, buttons) && buttons.some((b) => b.regexClassification !== "other");
  }
  function isOnlyButtonText(text, buttons) {
    let rest = text;
    for (const button of buttons) {
      rest = rest.replace(button.text, "");
    }
    return rest.replace(/\s+/g, "").length < 10;
  }
  function toPopupRoot(el, shadowHosts) {
    const text = getElementText(el);
    if (!text || !hasFragmentPatterns(text)) {
      return null;
    }
    const popup = toPopupData(el, shadowHosts, text);
    return popup && hasPopupButtons(text, popup.buttons) ? popup : null;
  }
  var MAX_FRAGMENT_EXPANSION_DEPTH = 6;
  var MAX_HIT_TEST_CLIMB_DEPTH = 8;
  function climbToPopup(el, maxDepth, toPopup, shouldStop) {
    for (let depth = 0; el && depth < maxDepth; depth++, el = getComposedParent(el)) {
      if (shouldStop?.(el) || el === document.body || el === document.documentElement || el.getBoundingClientRect().height > window.innerHeight) {
        return null;
      }
      const popup = toPopup(el);
      if (popup) {
        return popup;
      }
    }
    return null;
  }
  function expandPopupFragment(popup, shadowHosts) {
    if (hasFragmentPatterns(popup.text) && hasPopupButtons(popup.text, popup.buttons)) {
      return popup;
    }
    const parent = getComposedParent(popup.element);
    return climbToPopup(parent, MAX_FRAGMENT_EXPANSION_DEPTH, (el) => toPopupRoot(el, shadowHosts)) ?? popup;
  }
  function getComposedParent(el) {
    if (el.parentElement) {
      return el.parentElement;
    }
    const parent = el.parentNode;
    return parent instanceof ShadowRoot && parent.host instanceof HTMLElement ? parent.host : null;
  }
  function getFramePopupElement(doc) {
    const el = doc.body || doc.documentElement;
    const win = doc.defaultView;
    if (!el || !win || win.innerWidth === 0 || win.innerHeight === 0 || !isStyleVisible(el)) {
      return null;
    }
    return getElementText(el).trim() ? el : null;
  }
  function isStyleVisible(el) {
    return typeof el.checkVisibility !== "function" || el.checkVisibility({ checkVisibilityCSS: true });
  }
  function getElementText(el) {
    const text = el.innerText || "";
    if (!el.shadowRoot) {
      return text;
    }
    const shadowTexts = Array.from(el.shadowRoot.children, (child) => isRenderedTextElement(child) ? getElementText(child) : "");
    return [text, ...shadowTexts].filter((t) => t.trim()).join("\n");
  }
  function isRenderedTextElement(el) {
    return el instanceof HTMLElement && !["STYLE", "SCRIPT", "TEMPLATE", "NOSCRIPT", "LINK", "SLOT"].includes(el.tagName) && window.getComputedStyle(el).display !== "none";
  }
  function composedOverlaps(a, b) {
    return composedContains(a, b) || composedContains(b, a);
  }
  function composedContains(container, node) {
    if (container.contains(node)) {
      return true;
    }
    let root = node.getRootNode();
    while (root instanceof ShadowRoot) {
      if (container.contains(root.host)) {
        return true;
      }
      root = root.host.getRootNode();
    }
    return false;
  }
  function isPopupCandidateVisible(el) {
    return isElementVisible(el) && isStyleVisible(el) && isOnScreen(el);
  }
  function isOnScreen(el) {
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) {
      return window.getComputedStyle(el).overflow === "visible" && Array.from(el.children).some((child) => isOnScreen(child));
    }
    return rect.bottom > 0 && rect.right > 0 && rect.top < window.innerHeight && rect.left < window.innerWidth;
  }
  function isDialogLikeElement(node) {
    if (node.tagName === "DIALOG" && node.hasAttribute("open")) {
      return true;
    }
    if (node.getAttribute("role") === "dialog" || node.getAttribute("aria-modal") === "true") {
      return true;
    }
    return false;
  }
  function getPopupLikeElements(deadline) {
    const found = [];
    const shadowHosts = [];
    const roots = [document.documentElement];
    for (let i = 0; i < roots.length; i++) {
      if (i > 0 && performance.now() > deadline) {
        break;
      }
      const walker = document.createTreeWalker(
        roots[i],
        NodeFilter.SHOW_ELEMENT,
        // visit only element nodes
        {
          acceptNode(node) {
            if (node.shadowRoot) {
              shadowHosts.push(node);
              roots.push(node.shadowRoot);
            }
            if (node.tagName === "BODY") {
              return NodeFilter.FILTER_SKIP;
            }
            const style = window.getComputedStyle(node);
            if (style.display === "none") {
              return NodeFilter.FILTER_REJECT;
            }
            const cssPosition = style.position;
            if ((cssPosition === "fixed" || cssPosition === "sticky" || isDialogLikeElement(node)) && isPopupCandidateVisible(node)) {
              return NodeFilter.FILTER_ACCEPT;
            }
            if (performance.now() > deadline) {
              return NodeFilter.FILTER_REJECT;
            }
            return NodeFilter.FILTER_SKIP;
          }
        }
      );
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        found.push(node);
      }
    }
    return { elements: excludeContainers(found.filter((element) => getElementText(element).trim())), shadowHosts };
  }
  function getButtonData(el, shadowHosts) {
    const buttons = [];
    for (const b of excludeContainers(getButtonLikeElements(el, shadowHosts))) {
      if (!isElementVisible(b) || isDisabled(b)) {
        continue;
      }
      const text = getElementText(b).trim() || // <input> values do not appear in innerText
      (b instanceof HTMLInputElement && ["submit", "button"].includes(b.type) ? b.value?.trim() : "");
      if (text) {
        buttons.push({ text, element: b });
      }
    }
    return buttons;
  }
  function getButtonLikeElements(el, shadowHosts = findShadowHosts(el)) {
    const buttons = Array.from(el.querySelectorAll(BUTTON_LIKE_ELEMENT_SELECTOR));
    for (const host of shadowHosts) {
      if (composedContains(el, host)) {
        buttons.push(...host.shadowRoot.querySelectorAll(BUTTON_LIKE_ELEMENT_SELECTOR));
      }
    }
    return buttons;
  }
  function findShadowHosts(root) {
    const hosts = [];
    const candidates = root instanceof HTMLElement ? [root, ...root.querySelectorAll("*")] : root.querySelectorAll("*");
    for (const el of candidates) {
      if (el.shadowRoot) {
        hosts.push(el, ...findShadowHosts(el.shadowRoot));
      }
    }
    return hosts;
  }
  function isDisabled(el) {
    return "disabled" in el && Boolean(el.disabled) || el.hasAttribute("disabled");
  }
  function excludeContainers(elements) {
    const candidates = new Set(elements);
    const containers = /* @__PURE__ */ new Set();
    for (const el of elements) {
      for (let node = el.parentNode; node; node = node.parentNode || (node instanceof ShadowRoot ? node.host : null)) {
        if (candidates.has(node)) {
          containers.add(node);
        }
      }
    }
    return elements.filter((el) => !containers.has(el)).reverse();
  }

  // lib/cmps/base.ts
  var defaultRunContext = {
    main: true,
    frame: false,
    urlPattern: ""
  };
  var AutoConsentCMPBase = class {
    constructor(autoconsentInstance) {
      this.name = "BASERULE";
      this.runContext = defaultRunContext;
      this.autoconsent = autoconsentInstance;
    }
    get hasSelfTest() {
      throw new Error("Not Implemented");
    }
    get isIntermediate() {
      throw new Error("Not Implemented");
    }
    get isCosmetic() {
      throw new Error("Not Implemented");
    }
    mainWorldEval(snippetId) {
      const snippet = snippets[snippetId];
      if (!snippet) {
        this.autoconsent.config.logs.errors && console.warn("Snippet not found", snippetId);
        return Promise.resolve(false);
      }
      const logsConfig = this.autoconsent.config.logs;
      if (this.autoconsent.config.isMainWorld) {
        logsConfig.evals && console.log("inline eval:", snippetId, snippet);
        let result = false;
        try {
          result = !!snippet.call(globalThis);
        } catch (e) {
          logsConfig.evals && console.error("error evaluating rule", snippetId, e);
        }
        return Promise.resolve(result);
      }
      const snippetSrc = getFunctionBody(snippet);
      logsConfig.evals && console.log("async eval:", snippetId, snippetSrc);
      return requestEval(snippetSrc, snippetId).catch((e) => {
        logsConfig.evals && console.error("error evaluating rule", snippetId, e);
        return false;
      });
    }
    checkRunContext() {
      if (!this.checkFrameContext(isTopFrame())) {
        return false;
      }
      if (this.runContext.urlPattern && !this.hasMatchingUrlPattern()) {
        return false;
      }
      return true;
    }
    checkFrameContext(isTop) {
      const runCtx = {
        ...defaultRunContext,
        ...this.runContext
      };
      if (isTop && !runCtx.main) {
        return false;
      }
      if (!isTop && !runCtx.frame) {
        return false;
      }
      return true;
    }
    hasMatchingUrlPattern() {
      return Boolean(this.runContext?.urlPattern && window.location.href.match(this.runContext.urlPattern));
    }
    detectCmp() {
      throw new Error("Not Implemented");
    }
    async detectPopup() {
      return false;
    }
    optOut() {
      throw new Error("Not Implemented");
    }
    optIn() {
      throw new Error("Not Implemented");
    }
    openCmp() {
      throw new Error("Not Implemented");
    }
    async test() {
      return Promise.resolve(true);
    }
    async highlightElements(elements, all = false, delayTimeout = 2e3) {
      if (elements.length === 0) {
        return;
      }
      if (!all) {
        elements = [elements[0]];
      }
      this.autoconsent.sendContentMessage({
        type: "visualDelay",
        timeout: delayTimeout
      });
      for (const el of elements) {
        this.autoconsent.config.logs.rulesteps && console.log("highlighting", el);
        highlightNode(el);
      }
      await this.wait(delayTimeout);
      for (const el of elements) {
        unhighlightNode(el);
      }
    }
    // Implementing DomActionsProvider below:
    async clickElement(element) {
      if (this.autoconsent.config.visualTest) {
        await this.highlightElements([element]);
      }
      this.autoconsent.updateState({ clicks: this.autoconsent.state.clicks + 1 });
      return this.autoconsent.domActions.clickElement(element);
    }
    async click(selector, all = false) {
      if (this.autoconsent.config.visualTest) {
        await this.highlightElements(this.elementSelector(selector), all);
      }
      this.autoconsent.updateState({ clicks: this.autoconsent.state.clicks + 1 });
      return this.autoconsent.domActions.click(selector, all);
    }
    elementExists(selector) {
      return this.autoconsent.domActions.elementExists(selector);
    }
    elementVisible(selector, check) {
      return this.autoconsent.domActions.elementVisible(selector, check);
    }
    waitForElement(selector, timeout) {
      return this.autoconsent.domActions.waitForElement(selector, timeout);
    }
    waitForVisible(selector, timeout, check) {
      return this.autoconsent.domActions.waitForVisible(selector, timeout, check);
    }
    async waitForThenClick(selector, timeout, all, retries, retryInterval) {
      if (this.autoconsent.config.visualTest) {
        await this.highlightElements(this.elementSelector(selector), all);
      }
      this.autoconsent.updateState({ clicks: this.autoconsent.state.clicks + 1 });
      return this.autoconsent.domActions.waitForThenClick(selector, timeout, all, retries, retryInterval);
    }
    wait(ms) {
      return this.autoconsent.domActions.wait(ms);
    }
    hide(selector, method) {
      return this.autoconsent.domActions.hide(selector, method);
    }
    stylesheet(cssRule, stylesheetId) {
      return this.autoconsent.domActions.stylesheet(cssRule, stylesheetId);
    }
    removeClass(selector, className) {
      return this.autoconsent.domActions.removeClass(selector, className);
    }
    setStyle(selector, css) {
      return this.autoconsent.domActions.setStyle(selector, css);
    }
    addStyle(selector, css) {
      return this.autoconsent.domActions.addStyle(selector, css);
    }
    cookieContains(substring) {
      return this.autoconsent.domActions.cookieContains(substring);
    }
    prehide(selector) {
      return this.autoconsent.domActions.prehide(selector);
    }
    undoPrehide() {
      return this.autoconsent.domActions.undoPrehide();
    }
    querySingleReplySelector(selector, parent) {
      return this.autoconsent.domActions.querySingleReplySelector(selector, parent);
    }
    querySelectorChain(selectors) {
      return this.autoconsent.domActions.querySelectorChain(selectors);
    }
    elementSelector(selector) {
      return this.autoconsent.domActions.elementSelector(selector);
    }
    waitForMutation(selector) {
      return this.autoconsent.domActions.waitForMutation(selector);
    }
  };
  var AutoConsentCMP = class extends AutoConsentCMPBase {
    constructor(rule, autoconsentInstance) {
      super(autoconsentInstance);
      this.rule = rule;
      this.name = rule.name;
      this.runContext = rule.runContext || defaultRunContext;
    }
    get hasSelfTest() {
      return !!this.rule.test && this.rule.test.length > 0;
    }
    get isIntermediate() {
      return !!this.rule.intermediate;
    }
    get isCosmetic() {
      return !!this.rule.cosmetic;
    }
    get prehideSelectors() {
      return this.rule.prehideSelectors || [];
    }
    async detectCmp() {
      if (this.rule.detectCmp) {
        return this._runRulesSequentially(this.rule.detectCmp, this.autoconsent.config.logs.detectionsteps);
      }
      return false;
    }
    async detectPopup() {
      if (this.rule.detectPopup) {
        return this._runRulesSequentially(this.rule.detectPopup, this.autoconsent.config.logs.detectionsteps);
      }
      return false;
    }
    async optOut() {
      const logsConfig = this.autoconsent.config.logs;
      if (this.rule.optOut) {
        logsConfig.lifecycle && console.log("Initiated optOut()", this.rule.optOut);
        return this._runRulesSequentially(this.rule.optOut, this.autoconsent.config.logs.rulesteps);
      }
      return false;
    }
    async optIn() {
      const logsConfig = this.autoconsent.config.logs;
      if (this.rule.optIn) {
        logsConfig.lifecycle && console.log("Initiated optIn()", this.rule.optIn);
        return this._runRulesSequentially(this.rule.optIn, this.autoconsent.config.logs.rulesteps);
      }
      return false;
    }
    async openCmp() {
      if (this.rule.openCmp) {
        return this._runRulesSequentially(this.rule.openCmp, this.autoconsent.config.logs.rulesteps);
      }
      return false;
    }
    async test() {
      if (this.hasSelfTest && this.rule.test) {
        return this._runRulesSequentially(this.rule.test, this.autoconsent.config.logs.rulesteps);
      }
      return super.test();
    }
    async evaluateRuleStep(rule) {
      const results = [];
      const logsConfig = this.autoconsent.config.logs;
      if (rule.exists) {
        results.push(this.elementExists(rule.exists));
      }
      if (rule.visible) {
        results.push(this.elementVisible(rule.visible, rule.check));
      }
      if (rule.eval) {
        const res = this.mainWorldEval(rule.eval);
        results.push(res);
      }
      if (rule.waitFor) {
        results.push(this.waitForElement(rule.waitFor, rule.timeout));
      }
      if (rule.waitForVisible) {
        results.push(this.waitForVisible(rule.waitForVisible, rule.timeout, rule.check));
      }
      if (rule.click) {
        results.push(this.click(rule.click, rule.all));
      }
      if (rule.waitForThenClick) {
        results.push(this.waitForThenClick(rule.waitForThenClick, rule.timeout, rule.all, rule.retry, rule.retryInterval));
      }
      if (rule.wait) {
        results.push(this.wait(rule.wait));
      }
      if (rule.hide) {
        results.push(this.hide(rule.hide, rule.method));
      }
      if (rule.stylesheet !== void 0) {
        results.push(this.stylesheet(rule.stylesheet, rule.stylesheetId));
      }
      if (rule.removeClass !== void 0) {
        results.push(rule.selector ? this.removeClass(rule.selector, rule.removeClass) : false);
      }
      if (rule.setStyle !== void 0) {
        results.push(rule.selector ? this.setStyle(rule.selector, rule.setStyle) : false);
      }
      if (rule.addStyle !== void 0) {
        results.push(rule.selector ? this.addStyle(rule.selector, rule.addStyle) : false);
      }
      if (rule.cookieContains) {
        results.push(this.cookieContains(rule.cookieContains));
      }
      if (rule.if) {
        if (!rule.if.exists && !rule.if.visible) {
          console.error("invalid conditional rule", rule.if);
          return false;
        }
        if (!rule.then) {
          console.error('invalid conditional rule, missing "then" step', rule.if);
          return false;
        }
        const condition = await this.evaluateRuleStep(rule.if);
        logsConfig.rulesteps && console.log("Condition is", condition);
        if (condition) {
          results.push(this._runRulesSequentially(rule.then, logsConfig.rulesteps));
        } else if (rule.else) {
          results.push(this._runRulesSequentially(rule.else, logsConfig.rulesteps));
        } else {
          results.push(true);
        }
      }
      if (rule.any) {
        let resultOfAny = false;
        for (const step of rule.any) {
          if (await this.evaluateRuleStep(step)) {
            resultOfAny = true;
            break;
          }
        }
        results.push(resultOfAny);
      }
      if (results.length === 0) {
        logsConfig.errors && console.warn("Unrecognized rule", rule);
        return false;
      }
      const all = await Promise.all(results);
      const result = all.reduce((a, b) => a && b, true);
      if (rule.negated) {
        return !result;
      }
      return result;
    }
    async _runRulesParallel(rules) {
      const results = rules.map((rule) => this.evaluateRuleStep(rule));
      const detections = await Promise.all(results);
      return detections.every((r) => !!r);
    }
    async _runRulesSequentially(rules, logSteps = true) {
      for (const rule of rules) {
        logSteps && console.log("Running rule...", rule);
        const result = await this.evaluateRuleStep(rule);
        logSteps && console.log("...rule result", result);
        if (!result && !rule.optional) {
          return false;
        }
      }
      return true;
    }
  };
  var AutoConsentHeuristicCMP = class extends AutoConsentCMPBase {
    constructor(autoconsentInstance, mode = "reject") {
      super(autoconsentInstance);
      this.popups = [];
      this.name = "HEURISTIC";
      this.runContext = {
        main: true,
        frame: false
        // do not run in iframes for security reasons
      };
      this.mode = mode;
    }
    get hasSelfTest() {
      return true;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    async detectCmp() {
      await new Promise((resolve) => setTimeout(resolve, 0));
      this.autoconsent.config.performanceLoggingEnabled && performance.mark("heuristicDetectorStart");
      this.popups = getActionablePopups(
        this.mode,
        this.autoconsent.config.heuristicPopupSearchTimeout,
        this.autoconsent.config.enableHeuristicHitTest
      );
      this.autoconsent.config.performanceLoggingEnabled && performance.mark("heuristicDetectorEnd");
      this.autoconsent.config.performanceLoggingEnabled && performance.measure("heuristicDetector", "heuristicDetectorStart", "heuristicDetectorEnd");
      if (this.popups.length > 0) {
        this.name = `HEURISTIC-${this.popups[0].regexClassification?.toUpperCase()}`;
        return Promise.resolve(true);
      }
      return Promise.resolve(false);
    }
    async detectPopup() {
      if (this.popups.length > 0) {
        if (this.popups.length > 1) {
          this.autoconsent.config.logs.errors && console.warn("Heuristic found multiple popups");
        }
        return true;
      }
      return false;
    }
    getTargetButton() {
      const popup = this.popups[0];
      const level = popup.regexClassification;
      const buttons = popup.buttons;
      const targetButtonType = level === "reject" ? "reject" : level === "tier1" ? "acknowledge" : "accept";
      return buttons.find((button) => button.regexClassification === targetButtonType);
    }
    optOut() {
      const button = this.getTargetButton();
      if (button) {
        return this.clickElement(button.element);
      }
      return Promise.resolve(false);
    }
    optIn() {
      throw new Error("Not Implemented");
    }
    openCmp() {
      throw new Error("Not Implemented");
    }
    async test() {
      const button = this.getTargetButton();
      if (button) {
        await this.wait(500);
        return !isElementVisible(button.element);
      }
      return false;
    }
  };

  // lib/cmps/trustarc-top.ts
  var cookieSettingsButton = "#truste-show-consent";
  var shortcutOptOut = "#truste-consent-required";
  var shortcutOptIn = "#truste-consent-button";
  var popupContent = "#truste-consent-content";
  var bannerOverlay = "#trustarc-banner-overlay";
  var bannerContainer = "#truste-consent-track";
  var prefCenterDeclineAll = [
    ".truste_popframe.trustarc_newcm_container",
    'button[data-button-key="decline_all"], .trustarc-declineall-btn'
  ];
  var TrustArcTop = class extends AutoConsentCMPBase {
    constructor(autoconsentInstance) {
      super(autoconsentInstance);
      this.name = "TrustArc-top";
      this.prehideSelectors = [".trustarc-banner-container", `.truste_popframe,.truste_overlay,.truste_box_overlay,${bannerContainer}`];
      this.runContext = {
        main: true,
        frame: false
      };
      this._shortcutButton = null;
      this._optInDone = false;
      this._optOutDone = false;
    }
    get hasSelfTest() {
      return true;
    }
    get isIntermediate() {
      if (this._optInDone || this._optOutDone) {
        return false;
      }
      return !this._shortcutButton;
    }
    get isCosmetic() {
      return false;
    }
    async detectCmp() {
      const result = this.elementExists(`${cookieSettingsButton},${bannerContainer}`);
      if (result) {
        this._shortcutButton = document.querySelector(shortcutOptOut);
      }
      return result;
    }
    async detectPopup() {
      return this.elementVisible(`${popupContent},${bannerOverlay},${bannerContainer}`, "any");
    }
    async optOut() {
      if (this.elementExists(shortcutOptOut)) {
        const shortcutVisible = this.elementVisible(shortcutOptOut, "any");
        await this.click(shortcutOptOut);
        if (shortcutVisible || !this.elementExists(`${bannerContainer}.ta-show`)) {
          return true;
        }
        this._shortcutButton = null;
      }
      hideElements(getStyleElement(), `.truste_popframe, .truste_overlay, .truste_box_overlay, ${bannerContainer}`);
      await this.click(cookieSettingsButton);
      if (await this.waitForElement(prefCenterDeclineAll, 3e3)) {
        this._optOutDone = true;
        await this.click(prefCenterDeclineAll);
      }
      setTimeout(() => {
        getStyleElement().remove();
      }, 1e4);
      return true;
    }
    async optIn() {
      this._optInDone = true;
      return await this.click(shortcutOptIn);
    }
    async openCmp() {
      return true;
    }
    async test() {
      await this.wait(500);
      return await this.mainWorldEval("EVAL_TRUSTARC_TOP");
    }
  };

  // lib/cmps/cookiebot.ts
  var Cookiebot = class extends AutoConsentCMPBase {
    constructor() {
      super(...arguments);
      this.name = "Cybotcookiebot";
      this.prehideSelectors = [
        "#CybotCookiebotDialog,#CybotCookiebotDialogBodyUnderlay,#dtcookie-container,#cookiebanner,#cb-cookieoverlay,.modal--cookie-banner,#cookiebanner_outer,#CookieBanner"
      ];
    }
    get hasSelfTest() {
      return true;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    async detectCmp() {
      return await this.mainWorldEval("EVAL_COOKIEBOT_1");
    }
    async detectPopup() {
      return this.mainWorldEval("EVAL_COOKIEBOT_2");
    }
    async optOut() {
      if (this.elementVisible("#CybotCookiebotDialogBodyLevelButtonLevelOptinDeclineAll")) {
        return await this.click("#CybotCookiebotDialogBodyLevelButtonLevelOptinDeclineAll");
      }
      await this.wait(500);
      let res = await this.mainWorldEval("EVAL_COOKIEBOT_3");
      await this.wait(1e3);
      res = res && await this.mainWorldEval("EVAL_COOKIEBOT_4");
      if (this.elementVisible("#CybotCookiebotDialogBodyButtonDecline")) {
        return await this.click("#CybotCookiebotDialogBodyButtonDecline");
      }
      return res;
    }
    async optIn() {
      if (this.elementExists("#dtcookie-container")) {
        return await this.click(".h-dtcookie-accept");
      }
      await this.click(".CybotCookiebotDialogBodyLevelButton:not(:checked):enabled", true);
      await this.click("#CybotCookiebotDialogBodyLevelButtonAccept");
      await this.click("#CybotCookiebotDialogBodyButtonAccept");
      return true;
    }
    async test() {
      await this.wait(500);
      return await this.mainWorldEval("EVAL_COOKIEBOT_5");
    }
  };

  // lib/cmps/sourcepoint-frame.ts
  var SourcePoint = class extends AutoConsentCMPBase {
    constructor() {
      super(...arguments);
      this.name = "Sourcepoint-frame";
      this.prehideSelectors = ["div[id^='sp_message_container_'],.message-overlay", "#sp_privacy_manager_container"];
      this.ccpaNotice = false;
      this.ccpaPopup = false;
      this.runContext = {
        main: true,
        frame: true
      };
    }
    get hasSelfTest() {
      return false;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    async detectCmp() {
      const url = new URL(location.href);
      if (url.searchParams.has("message_id") && url.hostname === "ccpa-notice.sp-prod.net") {
        this.ccpaNotice = true;
        return true;
      }
      if (url.hostname === "ccpa-pm.sp-prod.net") {
        this.ccpaPopup = true;
        return true;
      }
      return (url.pathname === "/index.html" || url.pathname === "/privacy-manager/index.html" || url.pathname === "/ccpa_pm/index.html" || url.pathname === "/us_pm/index.html") && (url.searchParams.has("message_id") || url.searchParams.has("requestUUID") || url.searchParams.has("consentUUID"));
    }
    async detectPopup() {
      if (this.ccpaNotice) {
        return true;
      }
      if (this.ccpaPopup) {
        return await this.waitForElement(".priv-save-btn", 2e3);
      }
      await this.waitForElement(
        ".sp_choice_type_11,.sp_choice_type_12,.sp_choice_type_13,.sp_choice_type_ACCEPT_ALL,.sp_choice_type_SAVE_AND_EXIT",
        2e3
      );
      return !this.elementExists(".sp_choice_type_9");
    }
    async optIn() {
      await this.waitForElement(".sp_choice_type_11,.sp_choice_type_ACCEPT_ALL", 2e3);
      if (await this.click(".sp_choice_type_11")) {
        return true;
      }
      if (await this.click(".sp_choice_type_ACCEPT_ALL")) {
        return true;
      }
      return false;
    }
    isManagerOpen() {
      if (location.pathname === "/privacy-manager/index.html" || location.pathname === "/ccpa_pm/index.html") {
        return true;
      }
      if (location.pathname === "/us_pm/index.html" && !document.querySelector(".sp_choice_type_11,.sp_choice_type_ACCEPT_ALL")) {
        return true;
      }
      return false;
    }
    async optOut() {
      await this.wait(500);
      const logsConfig = this.autoconsent.config.logs;
      if (this.ccpaPopup) {
        const toggles = document.querySelectorAll(
          ".priv-purpose-container .sp-switch-arrow-block a.neutral.on .right"
        );
        for (const t of toggles) {
          t.click();
        }
        const switches = document.querySelectorAll(
          ".priv-purpose-container .sp-switch-arrow-block a.switch-bg.on"
        );
        for (const t of switches) {
          t.click();
        }
        return await this.click(".priv-save-btn");
      }
      if (this.elementVisible(".sp_choice_type_SE", "any")) {
        await this.click(
          [
            "xpath///div[contains(., 'Do not share my personal information') and contains(@class, 'switch-container')]",
            ".pm-switch[aria-checked=false] .slider"
          ],
          false
        );
        return await this.click(".sp_choice_type_SE");
      }
      if (!this.isManagerOpen()) {
        const manageSelector = '.sp_choice_type_12,[data-choice]:not([class*="sp_choice_type_"])';
        const actionable = await this.waitForVisible(`${manageSelector},.sp_choice_type_13`);
        if (!actionable) {
          return false;
        }
        if (this.elementVisible(".sp_choice_type_13", "any")) {
          return await this.click(".sp_choice_type_13");
        }
        await this.click(manageSelector);
        await waitFor(() => this.isManagerOpen(), 200, 100);
      }
      await this.waitForElement(".type-modal", 2e4);
      if (this.elementExists("[role=tablist]")) {
        await this.waitForElement("[role=tablist] [role=tab]", 1e4);
      }
      this.waitForThenClick(".ccpa-stack .pm-switch[aria-checked=true] .slider", 500, true);
      try {
        const rejectSelector1 = ".sp_choice_type_REJECT_ALL";
        const rejectSelector2 = ".reject-toggle";
        const path = await Promise.race([
          this.waitForElement(rejectSelector1, 2e3).then((success) => success ? 0 : -1),
          this.waitForElement(rejectSelector2, 2e3).then((success) => success ? 1 : -1),
          this.waitForElement(".pm-features", 2e3).then((success) => success ? 2 : -1)
        ]);
        if (path === 0) {
          await this.waitForVisible(rejectSelector1);
          return await this.click(rejectSelector1);
        } else if (path === 1) {
          await this.click(rejectSelector2);
        } else if (path === 2) {
          await this.waitForElement(".pm-features", 1e4);
          await this.click(".checked > span", true);
          await this.click(".chevron");
        }
      } catch (e) {
        logsConfig.errors && console.warn(e);
      }
      return await this.click(".sp_choice_type_SAVE_AND_EXIT");
    }
  };

  // lib/cmps/consentmanager.ts
  var ConsentManager = class extends AutoConsentCMPBase {
    constructor() {
      super(...arguments);
      this.name = "consentmanager.net";
      this.prehideSelectors = ["#cmpbox,#cmpbox2"];
      this.apiAvailable = false;
    }
    get hasSelfTest() {
      return this.apiAvailable;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    async detectCmp() {
      this.apiAvailable = await this.mainWorldEval("EVAL_CONSENTMANAGER_1");
      if (!this.apiAvailable) {
        return this.elementExists("#cmpbox");
      } else {
        return true;
      }
    }
    async detectPopup() {
      if (this.elementVisible("#cmpbox .cmpmore", "any")) {
        return true;
      } else if (this.apiAvailable) {
        await this.wait(500);
        return await this.mainWorldEval("EVAL_CONSENTMANAGER_2");
      }
      return false;
    }
    async optOut() {
      await this.wait(500);
      if (this.apiAvailable) {
        return await this.mainWorldEval("EVAL_CONSENTMANAGER_3");
      }
      if (await this.click(".cmpboxbtnno")) {
        return true;
      }
      if (this.elementExists(".cmpwelcomeprpsbtn")) {
        await this.click(".cmpwelcomeprpsbtn > a[aria-checked=true]", true);
        await this.click(".cmpboxbtnsave");
        return true;
      }
      await this.click(".cmpboxbtncustom");
      await this.waitForElement(".cmptblbox", 2e3);
      await this.click(".cmptdchoice > a[aria-checked=true]", true);
      await this.click(".cmpboxbtnyescustomchoices");
      this.hide("#cmpwrapper,#cmpbox", "display");
      return true;
    }
    async optIn() {
      if (this.apiAvailable) {
        return await this.mainWorldEval("EVAL_CONSENTMANAGER_4");
      }
      return await this.click(".cmpboxbtnyes");
    }
    async test() {
      if (this.apiAvailable) {
        return await this.mainWorldEval("EVAL_CONSENTMANAGER_5");
      }
      return false;
    }
  };

  // lib/cmps/evidon.ts
  var Evidon = class extends AutoConsentCMPBase {
    constructor() {
      super(...arguments);
      this.name = "Evidon";
    }
    get hasSelfTest() {
      return false;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    async detectCmp() {
      return this.elementExists("#_evidon_banner, #_evidon-barrier-wrapper");
    }
    async detectPopup() {
      return this.elementVisible("#_evidon_banner, #_evidon-barrier-wrapper #_evidon-banner", "any");
    }
    async optOut() {
      if (await this.click("#_evidon-decline-button, #_evidon-barrier-declinebutton, #_evidon_banner #RejectLink")) {
        return true;
      }
      hideElements(getStyleElement(), "#evidon-prefdiag-overlay,#evidon-prefdiag-background,#_evidon-background");
      await this.waitForThenClick("#_evidon-option-button");
      await this.waitForElement("#evidon-prefdiag-overlay", 5e3);
      await this.wait(500);
      await this.waitForThenClick("#evidon-prefdiag-decline");
      return true;
    }
    async optIn() {
      return await this.click("#_evidon-accept-button, #_evidon-banner-acceptbutton");
    }
  };

  // lib/cmps/onetrust.ts
  var Onetrust = class extends AutoConsentCMPBase {
    constructor() {
      super(...arguments);
      this.name = "Onetrust";
      this.prehideSelectors = ["#onetrust-banner-sdk,#onetrust-consent-sdk,.onetrust-pc-dark-filter,.js-consent-banner"];
    }
    get hasSelfTest() {
      return true;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    // Some sites pre-render the banner before the SDK loads, and clicks before then may be lost.
    // Sites that copy the markup without the SDK never get #onetrust-style, so only wait when the page loads the SDK.
    async waitForSdk() {
      if (this.elementExists("#onetrust-style")) {
        return;
      }
      const sdkRef = /cookielaw\.org|otSDKStub|otBannerSdk/;
      const sdkExpected = Array.from(document.scripts).some((s) => sdkRef.test(s.src) || !s.src && sdkRef.test(s.textContent || ""));
      if (sdkExpected) {
        await this.waitForElement("#onetrust-style", 1e4);
      }
    }
    async detectCmp() {
      return this.elementExists("#onetrust-banner-sdk") || this.elementVisible("#onetrust-pc-sdk", "any");
    }
    async detectPopup() {
      return this.elementVisible("#onetrust-banner-sdk,#onetrust-pc-sdk", "any");
    }
    async optOut() {
      await this.wait(500);
      await this.waitForSdk();
      if (this.elementVisible("#onetrust-reject-all-handler", "any")) {
        return await this.click("#onetrust-reject-all-handler");
      }
      if (this.elementVisible(".ot-pc-refuse-all-handler", "any")) {
        return await this.click(".ot-pc-refuse-all-handler");
      }
      if (this.elementVisible(".js-reject-cookies", "any")) {
        return await this.click(".js-reject-cookies");
      }
      if (this.elementVisible(".onetrust-close-btn-handler", "any")) {
        const closeBtn = document.querySelector(".onetrust-close-btn-handler");
        const btnText = closeBtn?.textContent?.toLowerCase() || "";
        const rejectPatterns = ["without", "ohne", "sans", "sin ", "zonder", "senza", "refuse", "decline", "reject", "ablehnen"];
        if (rejectPatterns.some((pattern) => btnText.includes(pattern))) {
          return await this.click(".onetrust-close-btn-handler");
        }
        const banner = document.getElementById("onetrust-banner-sdk");
        const isCloseOnlyNotice = banner?.classList.contains("ot-close-btn-link") && !this.elementExists(
          "#onetrust-accept-btn-handler,#onetrust-reject-all-handler,#onetrust-pc-btn-handler,.ot-sdk-show-settings,button.js-cookie-settings"
        );
        if (isCloseOnlyNotice) {
          return await this.click(".onetrust-close-btn-handler");
        }
      }
      if (this.elementExists("#onetrust-pc-btn-handler")) {
        await this.click("#onetrust-pc-btn-handler");
      } else {
        await this.click(".ot-sdk-show-settings,button.js-cookie-settings");
      }
      await this.waitForElement("#onetrust-consent-sdk", 2e3);
      await this.wait(1e3);
      await this.click("#onetrust-consent-sdk input.category-switch-handler:checked,.js-editor-toggle-state:checked", true);
      await this.wait(1e3);
      await this.waitForElement(".save-preference-btn-handler,.js-consent-save", 2e3);
      await this.click(".save-preference-btn-handler,.js-consent-save");
      await this.waitForVisible("#onetrust-banner-sdk", 5e3, "none");
      return true;
    }
    async optIn() {
      await this.waitForSdk();
      return await this.click("#onetrust-accept-btn-handler,#accept-recommended-btn-handler,.js-accept-cookies");
    }
    async test() {
      return await waitFor(() => this.mainWorldEval("EVAL_ONETRUST_1"), 10, 500);
    }
  };

  // lib/cmps/klaro.ts
  var Klaro = class extends AutoConsentCMPBase {
    constructor() {
      super(...arguments);
      this.name = "Klaro";
      this.prehideSelectors = [".klaro"];
      this.settingsOpen = false;
    }
    get hasSelfTest() {
      return true;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    async detectCmp() {
      if (this.elementExists(".klaro > .cookie-modal")) {
        this.settingsOpen = true;
        return true;
      }
      return this.elementExists(".klaro > .cookie-notice");
    }
    async detectPopup() {
      return this.elementVisible(".klaro > .cookie-notice,.klaro > .cookie-modal", "any");
    }
    async optOut() {
      const apiOptOutSuccess = await this.mainWorldEval("EVAL_KLARO_TRY_API_OPT_OUT");
      if (apiOptOutSuccess) {
        return true;
      }
      if (await this.click(".klaro .cn-decline")) {
        return true;
      }
      await this.mainWorldEval("EVAL_KLARO_OPEN_POPUP");
      if (await this.click(".klaro .cn-decline")) {
        return true;
      }
      await this.click(
        ".cm-purpose:not(.cm-toggle-all) > input:not(.half-checked,.required,.only-required),.cm-purpose:not(.cm-toggle-all) > div > input:not(.half-checked,.required,.only-required)",
        true
      );
      return await this.click(".cm-btn-accept,.cm-button");
    }
    async optIn() {
      if (await this.click(".klaro .cm-btn-accept-all")) {
        return true;
      }
      if (this.settingsOpen) {
        await this.click(".cm-purpose:not(.cm-toggle-all) > input.half-checked", true);
        return await this.click(".cm-btn-accept");
      }
      return await this.click(".klaro .cookie-notice .cm-btn-success");
    }
    async test() {
      return await this.mainWorldEval("EVAL_KLARO_1");
    }
  };

  // lib/cmps/uniconsent.ts
  var POPUP_SELECTOR = ".unic .unic-box,.unic .unic-bar,.unic .unic-modal";
  var SHADOW_HOST = "#uniccmp";
  var Uniconsent = class extends AutoConsentCMPBase {
    constructor() {
      super(...arguments);
      this.name = "Uniconsent";
    }
    get prehideSelectors() {
      return [".unic", ".modal:has(.unic)", SHADOW_HOST];
    }
    get hasSelfTest() {
      return true;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    // Newer versions render the popup inside an open shadow root on #uniccmp
    sel(selector) {
      return document.querySelector(SHADOW_HOST)?.shadowRoot ? [SHADOW_HOST, selector] : selector;
    }
    get root() {
      return document.querySelector(SHADOW_HOST)?.shadowRoot || document;
    }
    async detectCmp() {
      return this.elementExists(this.sel(POPUP_SELECTOR));
    }
    async detectPopup() {
      return this.elementVisible(this.sel(POPUP_SELECTOR), "any");
    }
    async optOut() {
      await this.waitForElement(this.sel(".unic button"), 1e3);
      if (this.elementVisible(this.sel(".unic .unic-reject-all-button"), "any")) {
        return this.rejectAll();
      }
      if (this.elementExists(this.sel(".unic .unic-manage-options-button"))) {
        await this.click(this.sel(".unic .unic-manage-options-button"));
      } else {
        this.root.querySelectorAll(".unic button").forEach((button) => {
          const text = button.textContent || "";
          if (text.includes("Manage Options") || text.includes("Optionen verwalten")) {
            button.click();
          }
        });
      }
      if (await this.waitForElement(this.sel(".unic .unic-reject-all-button"), 1e3)) {
        return this.rejectAll();
      }
      if (await this.waitForElement(this.sel(".unic input[type=checkbox]"), 1e3)) {
        await this.waitForElement(this.sel(".unic button"), 1e3);
        this.root.querySelectorAll(".unic input[type=checkbox]").forEach((c) => {
          if (c.checked) {
            c.click();
          }
        });
        if (this.elementExists(this.sel(".unic .unic-confirm-button"))) {
          await this.click(this.sel(".unic .unic-confirm-button"));
          await this.wait(500);
          return true;
        }
        const buttons = [...this.root.querySelectorAll(".unic button")];
        for (const pattern of [
          "Reject All",
          "Alle ablehnen",
          "Confirm Choices",
          "Save Choices",
          "Auswahl speichern",
          "Auswahl best\xE4tigen"
        ]) {
          const b = buttons.find((button) => (button.textContent || "").includes(pattern));
          if (b) {
            b.click();
            await this.wait(500);
            return true;
          }
        }
      }
      return false;
    }
    async rejectAll() {
      await this.click(this.sel(".unic .unic-reject-all-button"));
      await this.wait(500);
      return true;
    }
    async optIn() {
      if (this.elementExists(this.sel(".unic .unic-agree-all-button"))) {
        return this.click(this.sel(".unic .unic-agree-all-button"));
      }
      return this.waitForThenClick(this.sel(".unic #unic-agree"));
    }
    async test() {
      await this.wait(1e3);
      return this.elementVisible(this.sel(POPUP_SELECTOR), "none");
    }
  };

  // lib/cmps/tiktok.ts
  var Tiktok = class extends AutoConsentCMPBase {
    constructor() {
      super(...arguments);
      this.name = "tiktok.com";
    }
    get hasSelfTest() {
      return true;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    getShadowRoot() {
      const container = document.querySelector("tiktok-cookie-banner");
      if (!container) {
        return null;
      }
      return container.shadowRoot;
    }
    async detectCmp() {
      return this.elementExists("tiktok-cookie-banner");
    }
    async detectPopup() {
      const banner = this.getShadowRoot()?.querySelector(".tiktok-cookie-banner");
      return isElementVisible(banner);
    }
    async optOut() {
      const logsConfig = this.autoconsent.config.logs;
      const declineButton = this.getShadowRoot()?.querySelector(".button-wrapper button:first-child");
      if (declineButton) {
        logsConfig.rulesteps && console.log("[clicking]", declineButton);
        declineButton.click();
        return true;
      } else {
        logsConfig.errors && console.log("no decline button found");
        return false;
      }
    }
    async optIn() {
      const logsConfig = this.autoconsent.config.logs;
      const acceptButton = this.getShadowRoot()?.querySelector(".button-wrapper button:last-child");
      if (acceptButton) {
        logsConfig.rulesteps && console.log("[clicking]", acceptButton);
        acceptButton.click();
        return true;
      } else {
        logsConfig.errors && console.log("no accept button found");
        return false;
      }
    }
    async test() {
      const match = document.cookie.match(/cookie-consent=([^;]+)/);
      if (!match) {
        return false;
      }
      const value = JSON.parse(decodeURIComponent(match[1]));
      return Object.values(value).every((x) => typeof x !== "boolean" || x === false);
    }
  };

  // lib/cmps/admiral.ts
  var Admiral = class extends AutoConsentCMPBase {
    constructor() {
      super(...arguments);
      this.name = "Admiral";
      this.consentCardSelector = "div > div[class*=Card] > div[class*=Frame] > div[class*=Pills] > button[class*=Pills__StyledPill]";
    }
    getVrmNotice() {
      return Array.from(document.querySelectorAll("body > div")).find((element) => {
        const text = element.innerText || "";
        const rect = element.getBoundingClientRect();
        const style = getComputedStyle(element);
        return style.position === "fixed" && rect.width > 0 && rect.height > 0 && text.includes("Your Privacy") && text.includes("VRM") && text.includes("Admiral");
      });
    }
    isVisibleElement(element) {
      const rect = element.getBoundingClientRect();
      const style = getComputedStyle(element);
      return rect.width > 0 && rect.height > 0 && style.display !== "none" && style.visibility !== "hidden";
    }
    getVrmCloseButton() {
      const notice = this.getVrmNotice();
      const closeButton = notice?.querySelector('button[aria-label="Close"]');
      return closeButton && this.isVisibleElement(closeButton) ? closeButton : null;
    }
    get hasSelfTest() {
      return false;
    }
    get isIntermediate() {
      return false;
    }
    get isCosmetic() {
      return false;
    }
    async detectCmp() {
      return await this.elementExists(this.consentCardSelector) || Boolean(this.getVrmNotice());
    }
    async detectPopup() {
      return await this.elementVisible(this.consentCardSelector, "any") || Boolean(this.getVrmNotice());
    }
    async optOut() {
      const rejectAllSelector = "xpath///button[contains(., 'Afvis alle') or contains(., 'Reject all') or contains(., 'Odbaci sve') or contains(., 'Rechazar todo') or contains(., 'Atmesti visus') or contains(., 'Odm\xEDtnout v\u0161e') or contains(., '\u0391\u03C0\u03CC\u03C1\u03C1\u03B9\u03C8\u03B7 \u03CC\u03BB\u03C9\u03BD') or contains(., 'Rejeitar tudo') or contains(., 'T\xFCm\xFCn\xFC reddet') or contains(., '\u041E\u0442\u043A\u043B\u043E\u043D\u0438\u0442\u044C \u0432\u0441\u0435') or contains(., 'Noraid\u012Bt visu') or contains(., 'Avvisa alla') or contains(., 'Odrzu\u0107 wszystkie') or contains(., 'Alles afwijzen') or contains(., '\u041E\u0442\u0445\u0432\u044A\u0440\u043B\u044F\u043D\u0435 \u043D\u0430 \u0432\u0441\u0438\u0447\u043A\u0438') or contains(., 'Rifiuta tutto') or contains(., 'Zavrni vse') or contains(., 'Az \xF6sszes elutas\xEDt\xE1sa') or contains(., 'Respinge\u021Bi tot') or contains(., 'Alles ablehnen') or contains(., 'Tout rejeter') or contains(., 'Odmietnu\u0165 v\u0161etko') or contains(., 'L\xFCkka k\xF5ik tagasi') or contains(., 'Hylk\xE4\xE4 kaikki')]";
      if (await this.waitForElement(rejectAllSelector, 500)) {
        const rejectButton = this.elementSelector(rejectAllSelector)[0];
        if (rejectButton.disabled) {
          const cardBody = rejectButton.closest("div[class*=CardHeader]")?.parentElement?.querySelector("div[class*=CardBody]");
          if (cardBody) {
            cardBody.scrollTop = cardBody.scrollHeight;
          }
          await waitFor(() => !rejectButton.disabled, 10, 200);
        }
        return await this.click(rejectAllSelector);
      }
      const vrmCloseButton = this.getVrmCloseButton();
      if (vrmCloseButton) {
        return await this.clickElement(vrmCloseButton);
      }
      const purposesButtonSelector = "xpath///button[contains(., 'Zwecke') or contains(., '\u03A3\u03BA\u03BF\u03C0\u03BF\u03AF') or contains(., 'Purposes') or contains(., '\u0426\u0435\u043B\u0438') or contains(., 'Eesm\xE4rgid') or contains(., 'Tikslai') or contains(., 'Svrhe') or contains(., 'Cele') or contains(., '\xDA\u010Dely') or contains(., 'Finalidades') or contains(., 'M\u0113r\u0137i') or contains(., 'Scopuri') or contains(., 'Fines') or contains(., '\xC4ndam\xE5l') or contains(., 'Finalit\xE9s') or contains(., 'Doeleinden') or contains(., 'Tarkoitukset') or contains(., 'Scopi') or contains(., 'Ama\xE7lar') or contains(., 'Nameni') or contains(., 'C\xE9lok') or contains(., 'Form\xE5l')]";
      const saveAndExitSelector = "xpath///button[contains(., 'Spara & avsluta') or contains(., 'Save & exit') or contains(., 'Ulo\u017Eit a ukon\u010Dit') or contains(., 'Enregistrer et quitter') or contains(., 'Speichern & Verlassen') or contains(., 'Tallenna ja poistu') or contains(., 'I\u0161saugoti ir i\u0161eiti') or contains(., 'Opslaan & afsluiten') or contains(., 'Guardar y salir') or contains(., 'Shrani in zapri') or contains(., 'Ulo\u017Ei\u0165 a ukon\u010Di\u0165') or contains(., 'Kaydet ve \xE7\u0131k\u0131\u015F yap') or contains(., '\u0421\u043E\u0445\u0440\u0430\u043D\u0438\u0442\u044C \u0438 \u0432\u044B\u0439\u0442\u0438') or contains(., 'Salvesta ja v\xE4lju') or contains(., 'Salva ed esci') or contains(., 'Gem & afslut') or contains(., '\u0391\u03C0\u03BF\u03B8\u03AE\u03BA\u03B5\u03C5\u03C3\u03B7 \u03BA\u03B1\u03B9 \u03AD\u03BE\u03BF\u03B4\u03BF\u03C2') or contains(., 'Saglab\u0101t un iziet') or contains(., 'Ment\xE9s \xE9s kil\xE9p\xE9s') or contains(., 'Guardar e sair') or contains(., 'Zapisz & zako\u0144cz') or contains(., 'Salvare \u0219i ie\u0219ire') or contains(., 'Spremi i iza\u0111i') or contains(., '\u0417\u0430\u043F\u0430\u0437\u0432\u0430\u043D\u0435 \u0438 \u0438\u0437\u0445\u043E\u0434')]";
      if (await this.waitForThenClick(purposesButtonSelector) && await this.waitForVisible(saveAndExitSelector)) {
        const popupBody = this.elementSelector(saveAndExitSelector)[0].parentElement?.parentElement;
        const checkboxes = popupBody?.querySelectorAll("input[type=checkbox]:checked");
        checkboxes?.forEach((checkbox) => checkbox.click());
        return await this.click(saveAndExitSelector);
      }
      return false;
    }
    async optIn() {
      return await this.click(
        "xpath///button[contains(., 'Sprejmi vse') or contains(., 'Prihvati sve') or contains(., 'Godk\xE4nn alla') or contains(., 'Prija\u0165 v\u0161etko') or contains(., '\u041F\u0440\u0438\u043D\u044F\u0442\u044C \u0432\u0441\u0435') or contains(., 'Aceptar todo') or contains(., '\u0391\u03C0\u03BF\u03B4\u03BF\u03C7\u03AE \u03CC\u03BB\u03C9\u03BD') or contains(., 'Zaakceptuj wszystkie') or contains(., 'Accetta tutto') or contains(., 'Priimti visus') or contains(., 'Pie\u0146emt visu') or contains(., 'T\xFCm\xFCn\xFC kabul et') or contains(., 'Az \xF6sszes elfogad\xE1sa') or contains(., 'Accept all') or contains(., '\u041F\u0440\u0438\u0435\u043C\u0430\u043D\u0435 \u043D\u0430 \u0432\u0441\u0438\u0447\u043A\u0438') or contains(., 'Accepter alle') or contains(., 'Hyv\xE4ksy kaikki') or contains(., 'Tout accepter') or contains(., 'Alles accepteren') or contains(., 'Aktsepteeri k\xF5ik') or contains(., 'P\u0159ijmout v\u0161e') or contains(., 'Alles akzeptieren') or contains(., 'Aceitar tudo') or contains(., 'Accepta\u021Bi tot')]"
      );
    }
  };

  // lib/cmps/all.ts
  var dynamicCMPs = [TrustArcTop, Cookiebot, SourcePoint, ConsentManager, Evidon, Onetrust, Klaro, Uniconsent, Tiktok, Admiral];

  // lib/dom-actions.ts
  var DEFAULT_CLICK_RETRY_INTERVAL = 300;
  var CLICK_RETRY_POLL_INTERVAL = 50;
  var DomActions = class {
    constructor(autoconsentInstance) {
      this.autoconsentInstance = autoconsentInstance;
    }
    async clickElement(element) {
      if (!element || !(element instanceof HTMLElement)) {
        return false;
      }
      this.autoconsentInstance.config.logs.rulesteps && console.log("[clickElement]", element);
      element.click();
      return true;
    }
    async click(selector, all = false) {
      const elements = this.elementSelector(selector);
      this.autoconsentInstance.config.logs.rulesteps && console.log("[click]", selector, all, elements);
      if (elements.length > 0) {
        if (all) {
          for (const e of elements) {
            e.click();
            await new Promise((resolve) => setTimeout(resolve, 0));
          }
        } else {
          elements[0].click();
        }
      }
      return elements.length > 0;
    }
    elementExists(selector) {
      const exists = this.elementSelector(selector).length > 0;
      return exists;
    }
    elementVisible(selector, check = "all") {
      const elem = this.elementSelector(selector);
      const results = new Array(elem.length);
      elem.forEach((e, i) => {
        results[i] = isElementVisible(e);
      });
      if (check === "none") {
        return results.every((r) => !r);
      } else if (results.length === 0) {
        return false;
      } else if (check === "any") {
        return results.some((r) => r);
      }
      return results.every((r) => r);
    }
    waitForElement(selector, timeout = 1e4) {
      const interval = 200;
      const times = Math.ceil(timeout / interval);
      this.autoconsentInstance.config.logs.rulesteps && console.log("[waitForElement]", selector);
      return waitFor(() => this.elementSelector(selector).length > 0, times, interval);
    }
    waitForVisible(selector, timeout = 1e4, check = "any") {
      const interval = 200;
      const times = Math.ceil(timeout / interval);
      this.autoconsentInstance.config.logs.rulesteps && console.log("[waitForVisible]", selector);
      return waitFor(() => this.elementVisible(selector, check), times, interval);
    }
    async waitForThenClick(selector, timeout = 1e4, all = false, retries = 0, retryInterval = DEFAULT_CLICK_RETRY_INTERVAL) {
      await this.waitForElement(selector, timeout);
      let clicked = await this.click(selector, all);
      for (let attempt = 0; clicked && attempt < retries; attempt++) {
        const pollTimes = Math.ceil(retryInterval / CLICK_RETRY_POLL_INTERVAL);
        const isGone = await waitFor(() => !this.elementVisible(selector, "any"), pollTimes, CLICK_RETRY_POLL_INTERVAL);
        if (isGone) {
          break;
        }
        this.autoconsentInstance.config.logs.rulesteps && console.log("[waitForThenClick] retrying click", selector);
        clicked = await this.click(selector, all);
      }
      return clicked;
    }
    wait(ms) {
      this.autoconsentInstance.config.logs.rulesteps && this.autoconsentInstance.config.logs.waits && console.log("[wait]", ms);
      return new Promise((resolve) => {
        setTimeout(() => {
          resolve(true);
        }, ms);
      });
    }
    cookieContains(substring) {
      return document.cookie.includes(substring);
    }
    hide(selector, method) {
      this.autoconsentInstance.config.logs.rulesteps && console.log("[hide]", selector);
      const styleEl = getStyleElement();
      return hideElements(styleEl, selector, method);
    }
    stylesheet(cssRule, stylesheetId) {
      this.autoconsentInstance.config.logs.rulesteps && console.log("[stylesheet]", cssRule, stylesheetId);
      const styleEl = getStyleElement();
      return appendStylesheetRule(styleEl, cssRule, stylesheetId);
    }
    removeClass(selector, className) {
      const elements = this.elementSelector(selector);
      this.autoconsentInstance.config.logs.rulesteps && console.log("[removeClass]", selector, className, elements);
      elements.forEach((el) => el.classList.remove(className));
      return elements.length > 0;
    }
    setStyle(selector, css) {
      const elements = this.elementSelector(selector);
      this.autoconsentInstance.config.logs.rulesteps && console.log("[setStyle]", selector, css, elements);
      elements.forEach((el) => el.style.cssText = css);
      return elements.length > 0;
    }
    addStyle(selector, css) {
      const elements = this.elementSelector(selector);
      this.autoconsentInstance.config.logs.rulesteps && console.log("[addStyle]", selector, css, elements);
      elements.forEach((el) => el.style.cssText += "; " + css);
      return elements.length > 0;
    }
    prehide(selector) {
      const styleEl = getStyleElement("autoconsent-prehide");
      this.autoconsentInstance.config.logs.lifecycle && console.log("[prehide]", styleEl, location.href);
      return hideElements(styleEl, selector, "opacity");
    }
    undoPrehide() {
      const existingElement = getStyleElement("autoconsent-prehide");
      this.autoconsentInstance.config.logs.lifecycle && console.log("[undoprehide]", existingElement, location.href);
      existingElement.remove();
    }
    async createOrUpdateStyleSheet(cssText, styleSheet) {
      if (!styleSheet) {
        styleSheet = new CSSStyleSheet();
      }
      styleSheet = await styleSheet.replace(cssText);
      return styleSheet;
    }
    removeStyleSheet(styleSheet) {
      if (styleSheet) {
        styleSheet.replace("");
        return true;
      }
      return false;
    }
    querySingleReplySelector(selector, parent = document) {
      if (selector.startsWith("aria/")) {
        return [];
      }
      if (selector.startsWith("xpath/")) {
        const xpath = selector.slice(6);
        const result = document.evaluate(xpath, parent, null, XPathResult.ANY_TYPE, null);
        let node;
        const elements = [];
        while (node = result.iterateNext()) {
          elements.push(node);
        }
        return elements;
      }
      if (selector.startsWith("text/")) {
        return [];
      }
      if (selector.startsWith("pierce/")) {
        return [];
      }
      if (parent.shadowRoot) {
        return Array.from(parent.shadowRoot.querySelectorAll(selector));
      }
      if (parent.contentDocument?.querySelectorAll) {
        return Array.from(parent.contentDocument.querySelectorAll(selector));
      }
      return Array.from(parent.querySelectorAll(selector));
    }
    querySelectorChain(selectors) {
      let parent = document;
      let matches = [];
      for (const selector of selectors) {
        matches = this.querySingleReplySelector(selector, parent);
        if (matches.length === 0) {
          return [];
        }
        parent = matches[0];
      }
      return matches;
    }
    elementSelector(selector) {
      if (typeof selector === "string") {
        return this.querySingleReplySelector(selector);
      }
      return this.querySelectorChain(selector);
    }
    waitForMutation(selector, timeout = 6e4) {
      const node = this.elementSelector(selector);
      if (node.length === 0) {
        throw new Error(`${selector} did not match any elements`);
      }
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
          reject(new Error("Timed out waiting for mutation"));
          observer.disconnect();
        }, timeout);
        const observer = new MutationObserver(() => {
          clearTimeout(timer);
          observer.disconnect();
          resolve(true);
        });
        observer.observe(node[0], {
          subtree: true,
          childList: true,
          attributes: true
        });
      });
    }
  };

  // lib/encoding.ts
  var compactedRuleSteps = [
    ["exists", "e"],
    ["visible", "v"],
    ["waitForThenClick", "c"],
    ["click", "k"],
    ["waitFor", "w"],
    ["waitForVisible", "wv"],
    ["hide", "h"],
    ["cookieContains", "cc"]
  ];
  function decodeNullableBoolean(value) {
    if (value === 1) {
      return true;
    }
    if (value === 0) {
      return false;
    }
    return void 0;
  }
  function decodeRules(encoded) {
    if (encoded.v > 1) {
      throw new Error("Unsupported rule format.");
    }
    return encoded.r.filter((r) => r[0] <= SUPPORTED_RULE_STEP_VERSION).map((rule) => new CompactedCMPRule(rule, encoded.s));
  }
  var CompactedCMPRule = class {
    constructor(rule, strings) {
      this.intermediate = false;
      this.optIn = [];
      this.r = rule;
      this.s = strings;
      if (this.r[10] && this.r[10].intermediate) {
        this.intermediate = this.r[10].intermediate;
      }
    }
    _decodeRuleStep(step) {
      const clonedStep = { ...step };
      const decodeRuleStep = this._decodeRuleStep.bind(this);
      for (const [longKey, shortKey] of compactedRuleSteps) {
        if (clonedStep[shortKey] !== void 0) {
          clonedStep[longKey] = this.s[clonedStep[shortKey]];
          delete clonedStep[shortKey];
        }
      }
      if (step.if) {
        clonedStep.if = decodeRuleStep(step.if);
        clonedStep.then = step.then && step.then.map(decodeRuleStep);
        if (step.else) {
          clonedStep.else = step.else.map(decodeRuleStep);
        }
      }
      if (step.any) {
        clonedStep.any = step.any.map(decodeRuleStep);
      }
      return { ...clonedStep };
    }
    get minimumRuleStepVersion() {
      return this.r[0];
    }
    get name() {
      return this.r[1];
    }
    get cosmetic() {
      return decodeNullableBoolean(this.r[2]);
    }
    get runContext() {
      const runContext = {};
      const urlPattern = this.r[3];
      const mainFrame = this.r[4];
      const runInMainFrame = decodeNullableBoolean(Math.floor(mainFrame / 10) % 10);
      const runInSubFrame = decodeNullableBoolean(mainFrame % 10);
      if (runInMainFrame !== void 0) {
        runContext.main = runInMainFrame;
      }
      if (runInSubFrame !== void 0) {
        runContext.frame = runInSubFrame;
      }
      if (urlPattern !== "") {
        runContext.urlPattern = urlPattern;
      }
      return runContext;
    }
    get prehideSelectors() {
      return this.r[5].map((i) => this.s[i].toString());
    }
    get detectCmp() {
      return this.r[6].map(this._decodeRuleStep.bind(this));
    }
    get detectPopup() {
      return this.r[7].map(this._decodeRuleStep.bind(this));
    }
    get optOut() {
      return this.r[8].map(this._decodeRuleStep.bind(this));
    }
    get test() {
      return this.r[9].map(this._decodeRuleStep.bind(this));
    }
  };

  // lib/web.ts
  function filterCMPs(rules, config) {
    return rules.filter((cmp) => {
      return (!config.disabledCmps || !config.disabledCmps.includes(cmp.name)) && // CMP is not disabled
      (config.enableCosmeticRules || !cmp.isCosmetic) && // CMP is not cosmetic or cosmetic rules are enabled
      (config.enableGeneratedRules || !cmp.name.startsWith("auto_"));
    });
  }
  var _config;
  var AutoConsent = class {
    constructor(sendContentMessage, config = null, declarativeRules = null) {
      this.id = getRandomID();
      this.rules = [];
      __privateAdd(this, _config);
      this.state = {
        lifecycle: "loading",
        prehideOn: false,
        findCmpAttempts: 0,
        detectedCmps: [],
        detectedPopups: [],
        heuristicPatterns: [],
        heuristicSnippets: [],
        selfTest: null,
        clicks: 0,
        startTime: 0,
        endTime: 0
      };
      evalState.sendContentMessage = sendContentMessage;
      this.sendContentMessage = sendContentMessage;
      this.rules = [];
      this.updateState({ lifecycle: "loading" });
      this.addDynamicRules();
      if (config) {
        this.initialize(config, declarativeRules);
      } else {
        if (declarativeRules) {
          this.parseDeclarativeRules(declarativeRules);
        }
        const initMsg = {
          type: "init",
          url: window.location.href
        };
        sendContentMessage(initMsg);
        this.updateState({ lifecycle: "waitingForInitResponse" });
      }
      this.domActions = new DomActions(this);
    }
    get config() {
      if (!__privateGet(this, _config)) {
        throw new Error("AutoConsent is not initialized yet");
      }
      return __privateGet(this, _config);
    }
    initialize(config, declarativeRules) {
      const normalizedConfig = normalizeConfig(config);
      normalizedConfig.logs.lifecycle && console.log("autoconsent init", window.location.href);
      __privateSet(this, _config, normalizedConfig);
      if (!normalizedConfig.enabled) {
        normalizedConfig.logs.lifecycle && console.log("autoconsent is disabled");
        return;
      }
      if (declarativeRules) {
        this.parseDeclarativeRules(declarativeRules);
      }
      this.rules = filterCMPs(this.rules, normalizedConfig);
      if (this.shouldPrehide) {
        if (document.documentElement) {
          this.prehideElements();
        } else {
          const delayedPrehide = () => {
            window.removeEventListener("DOMContentLoaded", delayedPrehide);
            this.prehideElements();
          };
          window.addEventListener("DOMContentLoaded", delayedPrehide);
        }
      }
      if (document.readyState === "loading") {
        const onReady = () => {
          window.removeEventListener("DOMContentLoaded", onReady);
          this.start();
        };
        window.addEventListener("DOMContentLoaded", onReady);
      } else {
        this.start();
      }
      this.updateState({ lifecycle: "initialized" });
    }
    get shouldPrehide() {
      return this.config.enablePrehide && !this.config.visualTest;
    }
    saveFocus() {
      this.focusedElement = document.activeElement;
      if (this.focusedElement) {
        this.config.logs.lifecycle && console.log("saving focus", this.focusedElement, location.href);
      }
    }
    restoreFocus() {
      if (this.focusedElement) {
        this.config.logs.lifecycle && console.log("restoring focus", this.focusedElement, location.href);
        try {
          this.focusedElement.focus({ preventScroll: true });
        } catch (e) {
          this.config.logs.errors && console.warn("error restoring focus", e);
        }
        this.focusedElement = void 0;
      }
    }
    addDynamicRules() {
      dynamicCMPs.forEach((Cmp) => {
        this.rules.push(new Cmp(this));
      });
    }
    parseDeclarativeRules(declarativeRules) {
      const perfEnabled = __privateGet(this, _config)?.performanceLoggingEnabled;
      perfEnabled && performance.mark("parseDeclarativeRulesStart");
      if (declarativeRules.autoconsent) {
        declarativeRules.autoconsent.forEach((ruleset) => {
          this.addDeclarativeCMP(ruleset);
        });
      }
      if (declarativeRules.compact) {
        try {
          const rules = decodeRules(declarativeRules.compact);
          rules.forEach(this.addDeclarativeCMP.bind(this));
        } catch (e) {
          __privateGet(this, _config)?.logs.errors && console.error(e);
        }
      }
      perfEnabled && performance.mark("parseDeclarativeRulesEnd");
      perfEnabled && performance.measure("parseDeclarativeRules", "parseDeclarativeRulesStart", "parseDeclarativeRulesEnd");
    }
    addDeclarativeCMP(ruleset) {
      if ((ruleset.minimumRuleStepVersion || 1) <= SUPPORTED_RULE_STEP_VERSION) {
        this.rules.push(new AutoConsentCMP(ruleset, this));
      }
    }
    // start the detection process, possibly with a delay
    start() {
      scheduleWhenIdle(() => this._start());
    }
    async _start() {
      const logsConfig = this.config.logs;
      logsConfig.lifecycle && console.log(`Detecting CMPs on ${window.location.href}`);
      this.updateState({ lifecycle: "started" });
      const foundCmps = await this.findCmp(this.config.detectRetries);
      this.updateState({ detectedCmps: foundCmps.map((c) => c.name) });
      if (this.config.performanceLoggingEnabled) {
        this.updateState({ performance: this.measurePerformance() });
      }
      if (foundCmps.length === 0) {
        logsConfig.lifecycle && console.log("no CMP found", location.href);
        if (this.shouldPrehide) {
          this.undoPrehide();
        }
        this.updateState({ lifecycle: "nothingDetected" });
        return false;
      }
      this.updateState({ lifecycle: "cmpDetected" });
      const staticCmps = [];
      const cosmeticCmps = [];
      for (const cmp of foundCmps) {
        if (cmp.isCosmetic) {
          cosmeticCmps.push(cmp);
        } else {
          staticCmps.push(cmp);
        }
      }
      let result = false;
      let foundPopups = await this.detectPopups(staticCmps, async (cmp) => {
        result = await this.handlePopup(cmp);
      });
      if (foundPopups.length === 0) {
        foundPopups = await this.detectPopups(cosmeticCmps, async (cmp) => {
          result = await this.handlePopup(cmp);
        });
      }
      if (foundPopups.length === 0) {
        logsConfig.lifecycle && console.log("no popup found");
        if (this.shouldPrehide) {
          this.undoPrehide();
        }
        return false;
      }
      if (foundPopups.length > 1) {
        const errorDetails = {
          msg: `Found multiple CMPs, check the detection rules.`,
          cmps: foundPopups.map((cmp) => cmp.name)
        };
        logsConfig.errors && console.warn(errorDetails.msg, errorDetails.cmps);
        this.sendContentMessage({
          type: "autoconsentError",
          details: errorDetails
        });
      }
      return result;
    }
    async findCmp(retries) {
      const logsConfig = this.config.logs;
      this.updateState({ findCmpAttempts: this.state.findCmpAttempts + 1 });
      const foundCMPs = [];
      const isTop = isTopFrame();
      const siteSpecificRules = [];
      const genericRules = [];
      this.rules.forEach((cmp) => {
        if (cmp.checkFrameContext(isTop)) {
          const isSiteSpecific = !!cmp.runContext.urlPattern;
          if (cmp.hasMatchingUrlPattern()) {
            siteSpecificRules.push(cmp);
          } else if (!isSiteSpecific) {
            genericRules.push(cmp);
          }
        }
      });
      const heuristicEnabled = isTop && this.config.heuristicMode !== "off";
      const heuristicRules = heuristicEnabled && this.state.findCmpAttempts % 2 === 0 ? [new AutoConsentHeuristicCMP(this, this.config.heuristicMode)] : [];
      const rulesPriorityStages = [
        ["site-specific", siteSpecificRules],
        ["generic", genericRules],
        ["heuristic", heuristicRules]
      ];
      const runDetectCmp = async (cmp) => {
        try {
          const result = await cmp.detectCmp();
          if (result) {
            logsConfig.lifecycle && console.log(`Found CMP: ${cmp.name} ${window.location.href}`);
            this.sendContentMessage({
              type: "cmpDetected",
              url: location.href,
              cmp: cmp.name
            });
            foundCMPs.push(cmp);
          }
        } catch (e) {
          logsConfig.errors && console.warn(`error detecting ${cmp.name}`, e);
        }
      };
      const mutationObserver = this.domActions.waitForMutation("html");
      mutationObserver.catch(() => {
      });
      for (const [stageName, ruleGroup] of rulesPriorityStages) {
        logsConfig.lifecycle && ruleGroup.length > 0 && console.log(
          `Trying ${stageName} rules`,
          ruleGroup.map((r) => r.name)
        );
        this.config.performanceLoggingEnabled && performance.mark(`findCmpStage_${stageName}`);
        await Promise.all(ruleGroup.map(runDetectCmp));
        this.config.performanceLoggingEnabled && performance.mark(`findCmpStageEnd_${stageName}`);
        this.config.performanceLoggingEnabled && performance.measure(`findCmp_${stageName}`, `findCmpStage_${stageName}`, `findCmpStageEnd_${stageName}`);
        if (foundCMPs.length > 0) {
          break;
        }
      }
      this.detectHeuristics();
      if (foundCMPs.length === 0 && retries > 0) {
        const waitFor2 = [this.domActions.wait(500)];
        const heuristicSkipped = heuristicEnabled && heuristicRules.length === 0;
        if (this.state.findCmpAttempts > 1 && !heuristicSkipped) {
          waitFor2.push(mutationObserver);
        }
        try {
          await Promise.all(waitFor2);
        } catch (e) {
          return [];
        }
        return this.findCmp(retries - 1);
      }
      return foundCMPs;
    }
    detectHeuristics() {
      if (this.config.enableHeuristicDetection) {
        this.config.performanceLoggingEnabled && performance.mark("detectHeuristicsStart");
        const { patterns, snippets: snippets2 } = checkHeuristicPatterns(document.documentElement?.innerText || "", "page");
        if (patterns.length > 0 && (patterns.length !== this.state.heuristicPatterns.length || this.state.heuristicPatterns.some((p, i) => p !== patterns[i]))) {
          this.config.logs.lifecycle && console.log("Heuristic patterns found", patterns, snippets2);
          this.updateState({ heuristicPatterns: patterns, heuristicSnippets: snippets2 });
        }
        this.config.performanceLoggingEnabled && performance.mark("detectHeuristicsEnd");
        this.config.performanceLoggingEnabled && performance.measure("detectHeuristics", "detectHeuristicsStart", "detectHeuristicsEnd");
      }
    }
    /**
     * Detect if a CMP has a popup open. Fullfils with the CMP if a popup is open, otherwise rejects.
     */
    async detectPopup(cmp) {
      const isOpen = await this.waitForPopup(cmp).catch((error) => {
        this.config.logs.errors && console.warn(`error waiting for a popup for ${cmp.name}`, error);
        return false;
      });
      if (isOpen) {
        this.updateState({ detectedPopups: this.state.detectedPopups.concat([cmp.name]) });
        this.sendContentMessage({
          type: "popupFound",
          cmp: cmp.name,
          url: location.href
        });
        return cmp;
      }
      throw new Error("Popup is not shown");
    }
    /**
     * Detect if any of the CMPs has a popup open. Returns a list of CMPs with open popups.
     */
    async detectPopups(cmps, onFirstPopupAppears) {
      const tasks = cmps.map((cmp) => this.detectPopup(cmp));
      await Promise.any(tasks).then((cmp) => {
        this.detectHeuristics();
        onFirstPopupAppears(cmp);
      }).catch(() => {
      });
      const results = await Promise.allSettled(tasks);
      const popups = [];
      for (const result of results) {
        if (result.status === "fulfilled") {
          popups.push(result.value);
        }
      }
      return popups;
    }
    async handlePopup(cmp) {
      this.updateState({ lifecycle: "openPopupDetected", startTime: Date.now() });
      if (this.shouldPrehide && !this.state.prehideOn) {
        this.prehideElements();
      }
      this.foundCmp = cmp;
      if (this.config.autoAction === "optOut") {
        return await this.doOptOut();
      } else if (this.config.autoAction === "optIn") {
        return await this.doOptIn();
      } else {
        this.config.logs.lifecycle && console.log("waiting for opt-out signal...", location.href);
        return true;
      }
    }
    async doOptOut() {
      const logsConfig = this.config.logs;
      this.updateState({ lifecycle: "runningOptOut" });
      this.saveFocus();
      let optOutResult;
      if (!this.foundCmp) {
        logsConfig.errors && console.log("no CMP to opt out");
        optOutResult = false;
      } else {
        logsConfig.lifecycle && console.log(`CMP ${this.foundCmp.name}: opt out on ${window.location.href}`);
        optOutResult = await this.foundCmp.optOut();
        logsConfig.lifecycle && console.log(`${this.foundCmp.name}: opt out result ${optOutResult}`);
      }
      if (this.shouldPrehide) {
        this.undoPrehide();
      }
      this.sendContentMessage({
        type: "optOutResult",
        cmp: this.foundCmp ? this.foundCmp.name : "none",
        result: optOutResult,
        scheduleSelfTest: Boolean(this.foundCmp && this.foundCmp.hasSelfTest),
        url: location.href
      });
      if (optOutResult && this.foundCmp && !this.foundCmp.isIntermediate) {
        this.state.endTime = Date.now();
        logsConfig.lifecycle && console.log(
          `${this.foundCmp.name}: done in ${this.state.endTime - this.state.startTime}ms with ${this.state.clicks} clicks`
        );
        this.sendContentMessage({
          type: "autoconsentDone",
          cmp: this.foundCmp?.name,
          isCosmetic: this.foundCmp?.isCosmetic,
          url: location.href,
          duration: this.state.endTime - this.state.startTime,
          totalClicks: this.state.clicks
        });
        this.updateState({ lifecycle: "done" });
      } else {
        this.updateState({ lifecycle: optOutResult ? "optOutSucceeded" : "optOutFailed" });
      }
      this.restoreFocus();
      return optOutResult;
    }
    async doOptIn() {
      const logsConfig = this.config.logs;
      this.updateState({ lifecycle: "runningOptIn" });
      this.saveFocus();
      let optInResult;
      if (!this.foundCmp) {
        logsConfig.errors && console.log("no CMP to opt in");
        optInResult = false;
      } else {
        logsConfig.lifecycle && console.log(`CMP ${this.foundCmp.name}: opt in on ${window.location.href}`);
        optInResult = await this.foundCmp.optIn();
        logsConfig.lifecycle && console.log(`${this.foundCmp.name}: opt in result ${optInResult}`);
      }
      if (this.shouldPrehide) {
        this.undoPrehide();
      }
      this.sendContentMessage({
        type: "optInResult",
        cmp: this.foundCmp ? this.foundCmp.name : "none",
        result: optInResult,
        scheduleSelfTest: false,
        // self-tests are only for opt-out at the moment
        url: location.href
      });
      if (optInResult && this.foundCmp && !this.foundCmp.isIntermediate) {
        this.state.endTime = Date.now();
        logsConfig.lifecycle && console.log(
          `${this.foundCmp.name}: done in ${this.state.endTime - this.state.startTime}ms with ${this.state.clicks} clicks`
        );
        this.sendContentMessage({
          type: "autoconsentDone",
          cmp: this.foundCmp.name,
          isCosmetic: this.foundCmp.isCosmetic,
          url: location.href,
          duration: this.state.endTime - this.state.startTime,
          totalClicks: this.state.clicks
        });
        this.updateState({ lifecycle: "done" });
      } else {
        this.updateState({ lifecycle: optInResult ? "optInSucceeded" : "optInFailed" });
      }
      this.restoreFocus();
      return optInResult;
    }
    async doSelfTest() {
      const logsConfig = this.config.logs;
      let selfTestResult;
      if (!this.foundCmp) {
        logsConfig.errors && console.log("no CMP to self test");
        selfTestResult = false;
      } else {
        logsConfig.lifecycle && console.log(`CMP ${this.foundCmp.name}: self-test on ${window.location.href}`);
        selfTestResult = await this.foundCmp.test();
      }
      this.sendContentMessage({
        type: "selfTestResult",
        cmp: this.foundCmp ? this.foundCmp.name : "none",
        result: selfTestResult,
        url: location.href
      });
      this.updateState({ selfTest: selfTestResult });
      return selfTestResult;
    }
    async waitForPopup(cmp, retries = 10, interval = 500) {
      const logsConfig = this.config.logs;
      logsConfig.lifecycle && console.log("checking if popup is open...", cmp.name);
      let mutationObserver = null;
      if (this.config.enablePopupMutationObserver) {
        mutationObserver = this.domActions.waitForMutation("html", 1e4);
        mutationObserver.catch(() => {
        });
      }
      const isOpen = await cmp.detectPopup().catch((e) => {
        logsConfig.errors && console.warn(`error detecting popup for ${cmp.name}`, e);
        return false;
      });
      if (!isOpen && retries > 0) {
        if (mutationObserver) {
          try {
            await Promise.all([this.domActions.wait(interval), mutationObserver]);
          } catch (e) {
            logsConfig.lifecycle && console.log(cmp.name, "popup detection timed out waiting for DOM mutation");
          }
        } else {
          await this.domActions.wait(interval);
        }
        return this.waitForPopup(cmp, retries - 1, interval);
      }
      logsConfig.lifecycle && console.log(cmp.name, `popup is ${isOpen ? "open" : "not open"}`);
      return isOpen;
    }
    prehideElements() {
      const logsConfig = this.config.logs;
      const globalHidden = [
        "#didomi-popup,.didomi-popup-container,.didomi-popup-notice,.didomi-consent-popup-preferences,#didomi-notice,.didomi-popup-backdrop,.didomi-screen-medium"
      ];
      const selectors = this.rules.filter((rule) => rule.prehideSelectors && rule.checkRunContext()).reduce((selectorList, rule) => [...selectorList || [], ...rule.prehideSelectors || []], globalHidden);
      this.updateState({ prehideOn: true });
      setTimeout(() => {
        if (this.shouldPrehide && this.state.prehideOn && !["runningOptOut", "runningOptIn"].includes(this.state.lifecycle)) {
          logsConfig.lifecycle && console.log("Process is taking too long, unhiding elements");
          this.undoPrehide();
        }
      }, this.config.prehideTimeout || 2e3);
      return this.domActions.prehide(selectors.join(","));
    }
    undoPrehide() {
      this.updateState({ prehideOn: false });
      this.domActions.undoPrehide();
    }
    updateState(change) {
      Object.assign(this.state, change);
      this.sendContentMessage({
        type: "report",
        instanceId: this.id,
        url: window.location.href,
        mainFrame: isTopFrame(),
        state: this.state
      });
    }
    async receiveMessageCallback(message) {
      const logsConfig = __privateGet(this, _config)?.logs;
      if (logsConfig?.messages) {
        console.log("received from background", message, window.location.href);
      }
      switch (message.type) {
        case "initResp":
          this.initialize(message.config, message.rules);
          break;
        case "optIn":
          await this.doOptIn();
          break;
        case "optOut":
          await this.doOptOut();
          break;
        case "selfTest":
          await this.doSelfTest();
          break;
        case "evalResp":
          resolveEval(message.id, message.result);
          break;
        case "measurePerformance":
          this.updateState({ performance: this.measurePerformance() });
          break;
      }
    }
    measurePerformance() {
      const getRoundedPerformanceEntries = (name) => performance.getEntriesByName(name).map((m) => Number(m.duration.toFixed(3)));
      return {
        detectHeuristics: getRoundedPerformanceEntries("detectHeuristics"),
        heuristicDetector: getRoundedPerformanceEntries("heuristicDetector"),
        findCmpSiteSpecific: getRoundedPerformanceEntries("findCmp_site-specific"),
        findCmpGeneric: getRoundedPerformanceEntries("findCmp_generic"),
        findCmpHeuristic: getRoundedPerformanceEntries("findCmp_heuristic"),
        parseDeclarativeRules: getRoundedPerformanceEntries("parseDeclarativeRules")
      };
    }
  };
  _config = new WeakMap();

  // playwright/content.ts
  window.autoconsentHeuristics = { getPotentialPopups, getButtonData };
  if (!window.autoconsentReceiveMessage) {
    const consent = new AutoConsent(window.autoconsentSendMessage, null, { autoconsent: [] });
    window.autoconsentReceiveMessage = (message) => {
      return Promise.resolve(consent.receiveMessageCallback(message));
    };
  } else {
    console.warn("autoconsent already initialized", window.autoconsentReceiveMessage);
  }
})();

}
