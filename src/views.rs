use askama::Template;
use serde::Deserialize;

pub struct Layout {
    pub store_name: String,
    pub title: String,
    pub cart_count: u32,
    pub year: i16,
}

impl Layout {
    pub fn fallback() -> Self {
        Self {
            store_name: "Tienda".to_string(),
            title: "Algo salió mal".to_string(),
            cart_count: 0,
            year: current_year(),
        }
    }
}

pub fn current_year() -> i16 {
    jiff::Zoned::now().year()
}

#[derive(Template)]
#[template(path = "catalog.html")]
pub struct CatalogPage {
    pub layout: Layout,
    pub heading: String,
    pub query: String,
    pub count: u32,
    pub products: Vec<ProductCard>,
    pub previous_url: Option<String>,
    pub next_url: Option<String>,
    pub pages: Vec<PageLink>,
}

pub struct ProductCard {
    pub url: String,
    pub name: String,
    pub brand: Option<String>,
    pub image: Option<String>,
    pub price: String,
    pub compare_at: Option<String>,
    pub sold_out: bool,
    pub eager: bool,
}

pub struct PageLink {
    pub label: String,
    pub url: Option<String>,
    pub current: bool,
}

#[derive(Template)]
#[template(path = "product.html")]
pub struct ProductPage {
    pub layout: Layout,
    pub name: String,
    pub slug: String,
    pub brand: Option<String>,
    pub images: Vec<String>,
    pub price: String,
    pub compare_at: Option<String>,
    pub variants: Vec<VariantChoice>,
    pub can_buy: bool,
    pub description: String,
    pub error: Option<String>,
}

pub struct VariantChoice {
    pub id: String,
    pub label: String,
    pub available: bool,
    pub selected: bool,
}

#[derive(Template)]
#[template(path = "cart.html")]
pub struct CartPage {
    pub layout: Layout,
    pub count: u32,
    pub lines: Vec<CartLine>,
    pub subtotal: String,
    pub discount: Option<String>,
    pub shipping: Option<String>,
    pub shipping_promotions: Vec<PromotionLine>,
    pub tax: Option<String>,
    pub total: String,
    pub error: Option<String>,
}

pub struct CartLine {
    pub id: String,
    pub url: String,
    pub title: String,
    pub variant: Option<String>,
    pub image: Option<String>,
    pub unit_price: String,
    pub quantity: u32,
    pub less: u32,
    pub more: u32,
    pub total: String,
}

pub struct Summary {
    pub lines: Vec<SummaryLine>,
    pub subtotal: String,
    pub shipping: String,
    pub shipping_promotions: Vec<PromotionLine>,
    pub discount: Option<String>,
    pub tax: Option<String>,
    pub total: String,
    pub currency: String,
}

pub struct SummaryLine {
    pub image: Option<String>,
    pub quantity: u32,
    pub title: String,
    pub variant: Option<String>,
    pub total: String,
}

pub struct PromotionLine {
    pub name: String,
    pub amount: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailsForm {
    pub email: String,
    pub phone: String,
    pub first_name: String,
    pub last_name: String,
    pub address1: String,
    #[serde(default)]
    pub address2: String,
    #[serde(default)]
    pub department_code: String,
    #[serde(default)]
    pub province_code: String,
    #[serde(default)]
    pub district_code: String,
}

impl DetailsForm {
    pub fn trimmed(self) -> Self {
        Self {
            email: self.email.trim().to_string(),
            phone: self.phone.trim().to_string(),
            first_name: self.first_name.trim().to_string(),
            last_name: self.last_name.trim().to_string(),
            address1: self.address1.trim().to_string(),
            address2: self.address2.trim().to_string(),
            department_code: self.department_code,
            province_code: self.province_code,
            district_code: self.district_code,
        }
    }
}

pub struct AreaLabels {
    pub level1: &'static str,
    pub level2: &'static str,
    pub level3: &'static str,
}

pub struct AreaChoice {
    pub code: String,
    pub name: String,
    pub selected: bool,
}

#[derive(Template)]
#[template(path = "checkout.html")]
pub struct DetailsPage {
    pub layout: Layout,
    pub summary: Summary,
    pub form: DetailsForm,
    pub labels: AreaLabels,
    pub departments: Vec<AreaChoice>,
    pub provinces: Vec<AreaChoice>,
    pub districts: Vec<AreaChoice>,
    pub error: Option<String>,
}

#[derive(Template)]
#[template(path = "shipping.html")]
pub struct ShippingPage {
    pub layout: Layout,
    pub summary: Summary,
    pub contact: String,
    pub address: String,
    pub groups: Vec<ShippingGroupChoice>,
    pub error: Option<String>,
}

pub struct ShippingGroupChoice {
    pub legend: String,
    pub field: String,
    pub rates: Vec<RateChoice>,
}

pub struct RateChoice {
    pub key: String,
    pub name: String,
    pub detail: Option<String>,
    pub price: String,
    pub original: Option<String>,
    pub checked: bool,
}

#[derive(Template)]
#[template(path = "payment.html")]
pub struct PaymentPage {
    pub layout: Layout,
    pub summary: Summary,
    pub contact: String,
    pub address: String,
    pub shipping: Option<String>,
    pub methods: Vec<MethodChoice>,
    pub error: Option<String>,
}

pub struct MethodChoice {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Template)]
#[template(path = "order.html")]
pub struct OrderPage {
    pub layout: Layout,
    pub token: String,
    pub number: String,
    pub title: &'static str,
    pub date: Option<String>,
    pub progress: Vec<ProgressStep>,
    pub due: Option<String>,
    pub instructions: Option<Instructions>,
    pub lines: Vec<OrderLine>,
    pub ship_to: Option<ShipTo>,
    pub subtotal: String,
    pub shipping: String,
    pub discount: Option<String>,
    pub tax: Option<String>,
    pub total: String,
}

pub struct ProgressStep {
    pub label: &'static str,
    pub done: bool,
    pub current: bool,
}

pub struct OrderLine {
    pub url: Option<String>,
    pub image: Option<String>,
    pub title: String,
    pub variant: Option<String>,
    pub quantity: String,
    pub total: String,
}

pub struct ShipTo {
    pub name: String,
    pub address: String,
}

pub struct Instructions {
    pub method: String,
    pub description: Option<String>,
    pub accounts: Vec<String>,
    pub phone: Option<String>,
    pub holder: Option<String>,
    pub code: Option<String>,
    pub qr: Option<String>,
    pub link: Option<String>,
    pub expires: Option<String>,
}

#[derive(Template)]
#[template(path = "message.html")]
pub struct MessagePage {
    pub layout: Layout,
    pub heading: String,
    pub message: String,
}
