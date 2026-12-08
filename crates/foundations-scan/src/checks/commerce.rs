use crate::checks::{any_fact, has_order_commerce, has_payments_or_commerce, CHECK_READ_CAP};
use crate::{ext, is_minified, is_test_path, Project, State, TEMPLATE_EXTS, UI_EXTS};

/// True when the repository depends on an established billing or payment provider SDK.
pub(crate) fn has_billing_dep(p: &Project<'_>) -> bool {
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
        "react-native-purchases",
    ];
    JS_BILLING.iter().any(|d| p.any_dep(d))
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
        || p.other_dep("composer.json", "stripe/stripe-php")
}

/// Uses an established billing or payment provider SDK (Stripe, Paddle, LemonSqueezy, Shopify, etc.).
pub(crate) fn billing_provider(p: &Project<'_>) -> Option<State> {
    if p.notes_only() {
        return None;
    }
    if has_billing_dep(p) {
        return Some(State::Checked);
    }
    let has_provider_module = p.files.iter().any(|f| {
        if is_test_path(f) {
            return false;
        }
        let lower = f.to_ascii_lowercase();
        let n = crate::name(&lower);
        let is_code = matches!(
            ext(&lower),
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "rb" | "py" | "php" | "go" | "java" | "kt"
        );
        lower.contains("/shopify/")
            || lower.starts_with("lib/shopify")
            || (is_code
                && (n.contains("stripe")
                    || n.contains("paddle")
                    || n.contains("braintree")
                    || n.contains("paypal")
                    || n.contains("adyen")
                    || n.contains("lemonsqueezy")))
    });
    if has_provider_module {
        Some(State::Checked)
    } else if has_payments_or_commerce(p) {
        Some(State::Failing)
    } else {
        None
    }
}

/// Checkout uses hosted or tokenised payment elements without raw credit-card input fields.
pub(crate) fn hosted_checkout(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !has_payments_or_commerce(p) {
        return None;
    }
    let has_provider = billing_provider(p) == Some(State::Checked);
    let checkout_files: Vec<&String> = p
        .files
        .iter()
        .filter(|f| {
            if is_test_path(f) || is_minified(f) {
                return false;
            }
            let e = ext(f);
            if !(UI_EXTS.contains(&e) || TEMPLATE_EXTS.contains(&e))
                || matches!(e, "css" | "scss" | "sass" | "less")
            {
                return false;
            }
            let lower = f.to_ascii_lowercase();
            lower.contains("checkout")
                || lower.contains("payment")
                || lower.contains("billing")
                || lower.contains("card")
                || lower.contains("cart")
                || lower.contains("pay")
        })
        .collect();
    if any_fact(p, checkout_files, CHECK_READ_CAP, |f| f.has_raw_card_input)? {
        return Some(State::Failing);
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
        let in_email_dir =
            l.contains("/emails/") || l.contains("/email/") || l.contains("/mailers/");
        l.contains("order_mailer")
            || l.contains("order-mailer")
            || (in_email_dir
                && (l.contains("order") || l.contains("receipt") || l.contains("invoice"))
                && matches!(
                    ext(&l),
                    "html" | "erb" | "tsx" | "jsx" | "mjml" | "hbs" | "rb" | "ts" | "js"
                ))
    });
    if found {
        Some(State::Checked)
    } else if has_order_commerce(p) {
        Some(State::Failing)
    } else {
        None
    }
}

/// Sales tax / VAT calculation configured via tax provider, commerce platform, or Stripe Automatic Tax.
pub(crate) fn tax_handling(p: &Project<'_>) -> Option<State> {
    if p.notes_only() || !has_order_commerce(p) {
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
    let found = any_fact(p, candidates, CHECK_READ_CAP, |f| f.has_tax_handling)?;
    Some(if found { State::Checked } else { State::Failing })
}
