use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

use reqwest::{Client, Method, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub struct Storefront {
    http: Client,
    base_url: String,
    store: String,
}

impl Storefront {
    pub fn new(base_url: &str, store: &str) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("No se pudo crear el cliente HTTP");
        Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            store: store.to_string(),
        }
    }

    pub async fn settings(&self) -> Result<Settings, ApiError> {
        send(self.request(Method::GET, &["v1", "settings"])).await
    }

    pub async fn products(
        &self,
        page: u32,
        page_size: u32,
        search: &str,
    ) -> Result<ProductPage, ApiError> {
        let mut request = self
            .request(Method::GET, &["v1", "products"])
            .query(&[("page", page), ("pageSize", page_size)]);
        if !search.is_empty() {
            request = request.query(&[("search", search)]);
        }
        send(request).await
    }

    pub async fn product(&self, slug: &str) -> Result<Product, ApiError> {
        send(self.request(Method::GET, &["v1", "products", slug])).await
    }

    pub async fn create_cart(&self) -> Result<Cart, ApiError> {
        send(
            self.request(Method::POST, &["v1", "carts"])
                .json(&NewCart {}),
        )
        .await
    }

    pub async fn cart(&self, token: &str) -> Result<Cart, ApiError> {
        send(self.request(Method::GET, &["v1", "carts", token])).await
    }

    pub async fn add_item(
        &self,
        token: &str,
        variant_id: &str,
        quantity: u32,
    ) -> Result<Cart, ApiError> {
        let body = NewItem {
            variant_id,
            quantity,
        };
        send(
            self.request(Method::POST, &["v1", "carts", token, "items"])
                .json(&body),
        )
        .await
    }

    pub async fn update_item(
        &self,
        token: &str,
        item_id: &str,
        quantity: u32,
    ) -> Result<Cart, ApiError> {
        send(
            self.request(Method::PATCH, &["v1", "carts", token, "items", item_id])
                .json(&ItemQuantity { quantity }),
        )
        .await
    }

    pub async fn remove_item(&self, token: &str, item_id: &str) -> Result<(), ApiError> {
        check(self.request(Method::DELETE, &["v1", "carts", token, "items", item_id])).await?;
        Ok(())
    }

    pub async fn update_buyer(
        &self,
        token: &str,
        buyer: &BuyerInput<'_>,
    ) -> Result<Cart, ApiError> {
        send(
            self.request(Method::PATCH, &["v1", "carts", token, "buyer"])
                .json(buyer),
        )
        .await
    }

    pub async fn update_shipping_address(
        &self,
        token: &str,
        address: &AddressInput,
    ) -> Result<Cart, ApiError> {
        let body = Addresses {
            shipping_address: address,
        };
        send(
            self.request(Method::PATCH, &["v1", "carts", token, "addresses"])
                .json(&body),
        )
        .await
    }

    pub async fn shipping_options(&self, token: &str) -> Result<ShippingOptions, ApiError> {
        send(self.request(Method::GET, &["v1", "carts", token, "shipping-options"])).await
    }

    pub async fn set_shipping_method(
        &self,
        token: &str,
        method: &ShippingMethodInput,
    ) -> Result<Cart, ApiError> {
        send(
            self.request(Method::PUT, &["v1", "carts", token, "shipping-method"])
                .json(method),
        )
        .await
    }

    pub async fn checkout(&self, token: &str) -> Result<Checkout, ApiError> {
        send(self.request(Method::GET, &["v1", "carts", token, "checkout"])).await
    }

    pub async fn place_order(
        &self,
        token: &str,
        payment_method_code: &str,
    ) -> Result<PlacedOrder, ApiError> {
        let body = NewOrder {
            payment_method_code,
        };
        send(
            self.request(Method::POST, &["v1", "carts", token, "checkout"])
                .json(&body),
        )
        .await
    }

    pub async fn order_status(&self, status_token: &str) -> Result<OrderStatus, ApiError> {
        send(self.request(Method::GET, &["v1", "orders", "status", status_token])).await
    }

    pub async fn departments(&self, country: &str) -> Result<Vec<Area>, ApiError> {
        send(
            self.request(Method::GET, &["v1", "geo", "departments"])
                .query(&[("countryCode", country)]),
        )
        .await
    }

    pub async fn provinces(&self, country: &str, department: &str) -> Result<Vec<Area>, ApiError> {
        send(
            self.request(Method::GET, &["v1", "geo", "provinces"])
                .query(&[("countryCode", country), ("departmentCode", department)]),
        )
        .await
    }

    pub async fn districts(&self, country: &str, province: &str) -> Result<Vec<Area>, ApiError> {
        send(
            self.request(Method::GET, &["v1", "geo", "districts"])
                .query(&[("countryCode", country), ("provinceCode", province)]),
        )
        .await
    }

    fn request(&self, method: Method, segments: &[&str]) -> RequestBuilder {
        let mut url = self.base_url.clone();
        for segment in segments {
            url.push('/');
            url.push_str(&encode_segment(segment));
        }
        self.http
            .request(method, url)
            .header("x-Store-Domain", &self.store)
    }
}

async fn send<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, ApiError> {
    let response = check(request).await?;
    response.json().await.map_err(ApiError::Transport)
}

async fn check(request: RequestBuilder) -> Result<Response, ApiError> {
    let response = request.send().await.map_err(ApiError::Transport)?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let problem = response.json::<Problem>().await.unwrap_or_default();
    Err(ApiError::Problem {
        status: status.as_u16(),
        problem,
    })
}

fn encode_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[derive(Debug)]
pub enum ApiError {
    Problem { status: u16, problem: Problem },
    Transport(reqwest::Error),
}

impl ApiError {
    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Problem { status, .. } => Some(*status),
            ApiError::Transport(_) => None,
        }
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            ApiError::Problem { problem, .. } => problem.code.as_deref(),
            ApiError::Transport(_) => None,
        }
    }

    pub fn fields(&self) -> Vec<&str> {
        match self {
            ApiError::Problem { problem, .. } => {
                problem.field_errors.keys().map(String::as_str).collect()
            }
            ApiError::Transport(_) => Vec::new(),
        }
    }

    pub fn is_rejection(&self) -> bool {
        matches!(self.status(), Some(status) if status < 500)
    }

    pub fn is_cart_gone(&self) -> bool {
        matches!(self.code(), Some("Carts.NotFound" | "Carts.NotActive"))
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Problem { status, problem } => write!(
                formatter,
                "{status} {} {}",
                problem.code.as_deref().unwrap_or("-"),
                problem.detail.as_deref().unwrap_or("")
            ),
            ApiError::Transport(error) => write!(formatter, "{error}"),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub code: Option<String>,
    pub detail: Option<String>,
    #[serde(default)]
    pub field_errors: HashMap<String, Vec<String>>,
}

#[derive(Serialize)]
struct NewCart {}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewItem<'a> {
    variant_id: &'a str,
    quantity: u32,
}

#[derive(Serialize)]
struct ItemQuantity {
    quantity: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Addresses<'a> {
    shipping_address: &'a AddressInput,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewOrder<'a> {
    payment_method_code: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuyerInput<'a> {
    pub email: &'a str,
    pub phone: &'a str,
    pub first_name: &'a str,
    pub last_name: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddressInput {
    pub name: String,
    pub phone: String,
    pub address1: String,
    pub address2: Option<String>,
    pub department: String,
    pub department_code: String,
    pub province: String,
    pub province_code: String,
    pub district: Option<String>,
    pub district_code: Option<String>,
    pub city: String,
    pub country_code: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingMethodInput {
    pub seller_id: Option<String>,
    pub shipping_profile_id: Option<String>,
    pub shipping_method_id: String,
    pub rate_id: Option<String>,
    pub target: String,
    pub target_id: Option<String>,
    pub service_code: Option<String>,
}

impl ShippingMethodInput {
    pub fn new(group: &ShippingGroup, rate: &ShippingRate) -> Self {
        Self {
            seller_id: group.seller_id.clone(),
            shipping_profile_id: group.shipping_profile_id.clone(),
            shipping_method_id: rate.shipping_method_id.clone(),
            rate_id: rate.rate_id.clone(),
            target: rate.target.clone(),
            target_id: rate.target_id.clone(),
            service_code: rate.service_code.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Settings {
    pub store: Store,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Store {
    pub name: String,
    pub currency: String,
    pub country_code: String,
    pub time_zone: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductPage {
    pub products: Vec<ProductSummary>,
    pub total_count: u32,
    pub total_pages: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductSummary {
    pub name: String,
    pub slug: String,
    pub brand: Option<String>,
    pub image_url: Option<String>,
    pub price: f64,
    pub compare_at_price: Option<f64>,
    pub is_available: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Product {
    pub name: String,
    pub slug: String,
    pub brand: Option<String>,
    pub description: Option<String>,
    pub price: f64,
    pub compare_at_price: Option<f64>,
    pub image_url: Option<String>,
    #[serde(default)]
    pub images: Vec<Image>,
    #[serde(default)]
    pub variants: Vec<Variant>,
}

#[derive(Debug, Deserialize)]
pub struct Image {
    pub url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub id: String,
    pub sku: Option<String>,
    pub is_available: bool,
    #[serde(default)]
    pub options: Vec<VariantOption>,
}

#[derive(Debug, Deserialize)]
pub struct VariantOption {
    pub value: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CartStatus {
    InProgress,
    Abandoned,
    Completed,
    Cancelled,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cart {
    pub token: String,
    pub status: CartStatus,
    pub currency_code: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub shipping_address: Option<Address>,
    #[serde(default)]
    pub items: Vec<CartItem>,
    #[serde(default)]
    pub shipping_methods: Vec<CartShippingMethod>,
    #[serde(default)]
    pub promotions: Vec<CartPromotion>,
    pub totals: CartTotals,
}

impl Cart {
    pub fn is_open(&self) -> bool {
        matches!(self.status, CartStatus::InProgress | CartStatus::Abandoned)
    }

    pub fn needs_shipping(&self) -> bool {
        self.items.iter().any(|item| item.requires_shipping)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CartItem {
    pub id: String,
    pub title: String,
    pub variant_label: Option<String>,
    pub product_handle: Option<String>,
    pub thumbnail: Option<String>,
    pub quantity: u32,
    pub unit_price: f64,
    pub requires_shipping: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CartTotals {
    pub subtotal: f64,
    pub discount_total: f64,
    pub shipping_original_total: f64,
    pub shipping_total: f64,
    #[serde(default)]
    pub tax_total: f64,
    pub total: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CartPromotion {
    pub name: String,
    pub amount: f64,
    pub target: PromotionTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PromotionTarget {
    Items,
    Shipping,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Address {
    pub name: Option<String>,
    pub address1: Option<String>,
    pub address2: Option<String>,
    pub province: Option<String>,
    pub district: Option<String>,
    pub department_code: Option<String>,
    pub province_code: Option<String>,
    pub district_code: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CartShippingMethod {
    pub name: Option<String>,
    pub seller_id: Option<String>,
    pub shipping_profile_id: Option<String>,
    pub shipping_method_id: String,
    pub rate_id: Option<String>,
    pub target: String,
    pub target_id: Option<String>,
    pub service_code: Option<String>,
}

impl CartShippingMethod {
    pub fn key(&self) -> String {
        rate_key(
            &self.shipping_method_id,
            self.rate_id.as_deref(),
            &self.target,
            self.target_id.as_deref(),
            self.service_code.as_deref(),
        )
    }
}

#[derive(Debug, Deserialize)]
pub struct ShippingOptions {
    #[serde(default)]
    pub groups: Vec<ShippingGroup>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingGroup {
    pub seller_id: Option<String>,
    pub shipping_profile_id: Option<String>,
    pub seller_name: Option<String>,
    #[serde(default)]
    pub rates: Vec<ShippingRate>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingRate {
    pub shipping_method_id: String,
    pub rate_id: Option<String>,
    pub name: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub target: String,
    pub target_id: Option<String>,
    pub service_code: Option<String>,
    pub price: f64,
    pub discounted_price: Option<f64>,
    pub estimated_delivery_days: Option<u32>,
}

impl ShippingRate {
    pub fn key(&self) -> String {
        rate_key(
            &self.shipping_method_id,
            self.rate_id.as_deref(),
            &self.target,
            self.target_id.as_deref(),
            self.service_code.as_deref(),
        )
    }
}

fn rate_key(
    shipping_method_id: &str,
    rate_id: Option<&str>,
    target: &str,
    target_id: Option<&str>,
    service_code: Option<&str>,
) -> String {
    [
        shipping_method_id,
        rate_id.unwrap_or_default(),
        target,
        target_id.unwrap_or_default(),
        service_code.unwrap_or_default(),
    ]
    .join("|")
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkout {
    pub cart: Cart,
    pub payment_methods: PaymentMethods,
}

#[derive(Debug, Deserialize)]
pub struct PaymentMethods {
    #[serde(default)]
    pub methods: Vec<PaymentMethod>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckoutMode {
    Embedded,
    Redirect,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentMethod {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub is_active: bool,
    pub checkout_mode: Option<CheckoutMode>,
    pub phone_number: Option<String>,
    pub account_holder: Option<String>,
    pub qr_image_url: Option<String>,
    #[serde(default)]
    pub bank_accounts: Vec<BankAccount>,
}

impl PaymentMethod {
    pub fn is_supported(&self) -> bool {
        self.is_active && self.checkout_mode != Some(CheckoutMode::Embedded)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BankAccountType {
    Savings,
    Checking,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankAccount {
    pub bank_name: String,
    pub account_type: BankAccountType,
    pub account_number: String,
    pub interbank_account_number: Option<String>,
    pub account_holder: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum PaymentActionKind {
    #[serde(rename = "none")]
    NoAction,
    #[serde(rename = "redirect")]
    Redirect,
    #[serde(rename = "embedded")]
    Embedded,
    #[serde(rename = "qrCode")]
    QrCode,
    #[serde(rename = "voucher")]
    Voucher,
    #[serde(rename = "threeDS")]
    ThreeDs,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacedOrder {
    pub order_number: String,
    pub status_token: String,
    pub payment: Option<Payment>,
}

impl PlacedOrder {
    pub fn redirect_url(&self) -> Option<&str> {
        let payment = self.payment.as_ref()?;
        if payment.action_kind != PaymentActionKind::Redirect {
            return None;
        }
        payment.action.as_ref()?.url.as_deref()
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payment {
    pub action_kind: PaymentActionKind,
    pub action: Option<PaymentAction>,
}

#[derive(Debug, Deserialize)]
pub struct PaymentAction {
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OrderStep {
    Pending,
    Confirmed,
    Shipped,
    OutForDelivery,
    Delivered,
    Cancelled,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaymentStatus {
    Pending,
    Authorized,
    Captured,
    Failed,
    Cancelled,
    Refunded,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderStatus {
    pub order: Order,
    pub step: OrderStep,
    pub balance_due: f64,
    #[serde(default)]
    pub payment_methods: Vec<PaymentMethod>,
    pub pending_payment: Option<PendingPayment>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub order_number: String,
    pub order_date: Option<String>,
    pub currency_code: String,
    pub sub_total: f64,
    pub discount: f64,
    pub shipping: f64,
    #[serde(default)]
    pub tax: f64,
    pub total: f64,
    pub shipping_address: Option<Address>,
    pub shipping_address_summary: Option<String>,
    #[serde(default)]
    pub items: Vec<OrderItem>,
    #[serde(default)]
    pub payments: Vec<OrderPayment>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderItem {
    pub title: String,
    pub variant_title: Option<String>,
    pub thumbnail: Option<String>,
    pub product_handle: Option<String>,
    pub quantity: f64,
    pub sub_total: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderPayment {
    pub payment_code: Option<String>,
    pub payment_status: PaymentStatus,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPayment {
    pub payment_method_code: Option<String>,
    pub action_url: Option<String>,
    pub qr_image_url: Option<String>,
    pub voucher_code: Option<String>,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Area {
    pub code: String,
    pub name: String,
}
