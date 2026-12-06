use crate::{ext, is_minified, is_test_path, Project, State, TEMPLATE_EXTS, UI_EXTS};

/// Uses an established billing or payment provider SDK (Stripe, Paddle, LemonSqueezy, Shopify, etc.).
pub(crate) fn billing_provider(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const JS_BILLING: &[&str] = &[
        "stripe",
        "@stripe/stripe-js",
        "@stripe/react-stripe-js",
        "@stripe/stripe-react-native",
        "@better-auth/stripe",
        "@paddle/paddle-js",
        "@paddle/paddle-node-sdk",
        "@lemonsqueezy/lemonsqueezy.js",
        "@polar-sh/sdk",
        "chargebee",
        "braintree",
        "@paypal/react-paypal-js",
        "@paypal/checkout-server-sdk",
        "@shopify/hydrogen",
        "@medusajs/js-sdk",
        "@medusajs/framework",
        "@medusajs/payment-stripe",
        "@saleor/auth-sdk",
        "sharetribe-flex-sdk",
        "react-native-purchases",
    ];
    let has_dep = JS_BILLING.iter().any(|d| p.any_dep(d))
        || p.dep_prefix("@stripe/")
        || p.dep_prefix("@paddle/")
        || p.dep_prefix("@polar-sh/")
        || p.other_dep("Gemfile", "stripe")
        || p.other_dep("Gemfile", "spree_stripe")
        || p.other_dep("Gemfile", "spree_paypal_checkout")
        || p.other_dep("Gemfile", "spree_adyen")
        || p.other_dep("Gemfile", "pay")
        || p.other_dep("pyproject.toml", "stripe")
        || p.other_dep("requirements.txt", "stripe")
        || p.other_dep("go.mod", "github.com/stripe/stripe-go")
        || p.other_dep("composer.json", "laravel/cashier")
        || p.other_dep("composer.json", "stripe/stripe-php");
    if has_dep {
        return Some(State::Checked);
    }
    let has_shopify_or_stripe_module = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        lower.contains("/shopify/")
            || lower.starts_with("lib/shopify")
            || lower.contains("stripe-checkout")
            || lower.contains("stripe_checkout")
    });
    Some(if has_shopify_or_stripe_module {
        State::Checked
    } else {
        State::Failing
    })
}

/// Checkout uses hosted or tokenised payment elements without raw credit-card input fields.
pub(crate) fn hosted_checkout(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    let has_provider = billing_provider(p) == Some(State::Checked);
    let mut checkout_files: Vec<&String> = Vec::new();
    for f in &p.files {
        if is_test_path(f) || is_minified(f) {
            continue;
        }
        let e = ext(f);
        if !(UI_EXTS.contains(&e) || TEMPLATE_EXTS.contains(&e)) {
            continue;
        }
        if matches!(e, "css" | "scss" | "sass" | "less") {
            continue;
        }
        let lower = f.to_ascii_lowercase();
        if lower.contains("checkout")
            || lower.contains("payment")
            || lower.contains("billing")
            || lower.contains("card")
            || lower.contains("cart")
            || lower.contains("pay")
        {
            checkout_files.push(f);
        }
    }
    let mut iter = checkout_files.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_raw_card_input {
            return Some(State::Failing);
        }
    }
    has_provider.then_some(State::Checked)
}

/// Transactional order confirmation or receipt email templates/mailers present.
pub(crate) fn order_emails(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    if p.other_dep("Gemfile", "spree_emails") {
        return Some(State::Checked);
    }
    let found = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let l = f.to_ascii_lowercase();
        let in_email_dir = l.contains("/emails/")
            || l.contains("/email/")
            || l.contains("/mailers/")
            || l.contains("transaction-processes/");
        let is_order_mail = l.contains("order_mailer")
            || l.contains("order-mailer")
            || l.contains("purchase-new-order")
            || l.contains("booking-money-paid")
            || (in_email_dir
                && (l.contains("order") || l.contains("receipt") || l.contains("invoice"))
                && matches!(
                    ext(&l),
                    "html" | "erb" | "tsx" | "jsx" | "mjml" | "hbs" | "rb" | "ts" | "js"
                ));
        is_order_mail
    });
    Some(if found { State::Checked } else { State::Failing })
}

/// Sales tax / VAT calculation configured via tax provider, commerce platform, or Stripe Automatic Tax.
pub(crate) fn tax_handling(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    const TAX_DEPS: &[&str] = &[
        "taxjar",
        "avatax",
        "@paddle/paddle-js",
        "@paddle/paddle-node-sdk",
        "@lemonsqueezy/lemonsqueezy.js",
        "@polar-sh/sdk",
        "@shopify/hydrogen",
        "@medusajs/js-sdk",
        "@medusajs/framework",
        "@saleor/auth-sdk",
        "@opencollective/taxes",
    ];
    let has_dep = TAX_DEPS.iter().any(|d| p.any_dep(d))
        || p.other_dep("Gemfile", "spree_avalara")
        || p.other_dep("Gemfile", "taxjar-ruby");
    if has_dep {
        return Some(State::Checked);
    }
    let candidates: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if is_test_path(f) || is_minified(f) {
                return false;
            }
            let l = f.to_ascii_lowercase();
            matches!(
                ext(&l),
                "ts" | "tsx" | "js" | "jsx" | "mjs" | "go" | "py" | "rb" | "php"
            ) && (l.contains("checkout")
                || l.contains("cart")
                || l.contains("order")
                || l.contains("tax")
                || l.contains("stripe")
                || l.contains("shopify")
                || l.contains("server"))
        })
        .collect();
    let mut iter = candidates.into_iter();
    while let Some(f) = iter.next() {
        let Some(facts) = p.fact(f) else {
            p.prefetch_after(f, iter);
            return None;
        };
        if facts.has_tax_handling {
            return Some(State::Checked);
        }
    }
    Some(State::Failing)
}
