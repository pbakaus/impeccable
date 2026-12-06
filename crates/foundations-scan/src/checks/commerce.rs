use crate::{is_test_path, Project, State};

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
