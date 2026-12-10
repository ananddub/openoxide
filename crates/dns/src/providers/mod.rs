mod cloudflare;
mod hostinger;
mod infomaniak;
mod ovh;
mod porkbun;
mod route53;
mod spaceship;

use crate::{Credentials, Kind, Provider, Result};

pub(crate) fn build(kind: Kind, mut credentials: Credentials, endpoint: Option<&str>) -> Result<Box<dyn Provider>> {
    let mut take = |field: &str| {
        credentials
            .remove(field)
            .map(|value| value.trim().to_string())
            .unwrap_or_default()
    };

    Ok(match kind {
        Kind::Cloudflare => Box::new(cloudflare::Cloudflare::new(take("apiToken"), endpoint)?),
        Kind::Hostinger => Box::new(hostinger::Hostinger::new(take("apiToken"), endpoint)?),
        Kind::Infomaniak => Box::new(infomaniak::Infomaniak::new(take("apiToken"), endpoint)?),
        Kind::Route53 => Box::new(route53::Route53::new(
            take("accessKeyId"),
            take("secretAccessKey"),
            endpoint,
        )),
        Kind::Porkbun => Box::new(porkbun::Porkbun::new(take("apiKey"), take("secretApiKey"), endpoint)?),
        Kind::Spaceship => Box::new(spaceship::Spaceship::new(take("apiKey"), take("apiSecret"), endpoint)?),
        Kind::Ovh => {
            let region = take("endpoint");
            Box::new(ovh::Ovh::new(
                &region,
                take("applicationKey"),
                take("applicationSecret"),
                take("consumerKey"),
                endpoint,
            )?)
        }
    })
}
