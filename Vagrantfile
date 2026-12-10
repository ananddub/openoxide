# Local test VPS (Ubuntu 24.04 + Docker + SSH) using KVM/libvirt.
# Usage:
#   vagrant up --provider=libvirt
#   vagrant ssh-config
#   vagrant destroy -f

Vagrant.configure("2") do |config|
  config.vm.box = "bento/ubuntu-24.04"
  config.vm.hostname = "openoxide-test-vps"

  config.vm.provider :libvirt do |lv|
    lv.memory = 2048
    lv.cpus = 2
  end

  config.vm.provision "shell", inline: <<-SHELL
    set -euo pipefail
    export DEBIAN_FRONTEND=noninteractive

    if ! command -v docker >/dev/null 2>&1; then
      apt-get update -qq
      apt-get install -y -qq ca-certificates curl git ufw
      curl -fsSL https://get.docker.com | sh
      usermod -aG docker vagrant
      systemctl enable --now docker
    fi

    # Allow passwordless sudo + root key copy for testing SSH provisioning
    mkdir -p /root/.ssh
    chmod 700 /root/.ssh
    if [ -f /home/vagrant/.ssh/authorized_keys ]; then
      cp /home/vagrant/.ssh/authorized_keys /root/.ssh/authorized_keys
      chmod 600 /root/.ssh/authorized_keys
    fi

    sed -i 's/^#*PermitRootLogin.*/PermitRootLogin prohibit-password/' /etc/ssh/sshd_config
    systemctl restart ssh || systemctl restart sshd

    echo "============================================================"
    echo "OpenOxide Test VPS is ready!"
    echo "IP: $(hostname -I | awk '{print $1}')"
    echo "SSH: vagrant / root (via vagrant ssh-config private key)"
    echo "Docker: $(docker --version)"
    echo "============================================================"
  SHELL
end
